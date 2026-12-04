//! Parses `FSCTL_QUERY_FILE_LAYOUT` output buffers into a [`Tree`]. Pure byte
//! parsing with fixed offsets, so it builds and is tested on every OS; only
//! the ioctl that fills the buffers is Windows code.
//!
//! Layouts (all little endian, offsets in bytes):
//! - `QUERY_FILE_LAYOUT_OUTPUT`: FileEntryCount u32 @0, FirstFileOffset u32 @4,
//!   Flags u32 @8, Reserved u32 @12;
//! - `FILE_LAYOUT_ENTRY` (relative to the output buffer): Version @0,
//!   NextFileOffset @4, Flags @8, FileAttributes @12, FileReferenceNumber u64
//!   @16, FirstNameOffset @24, FirstStreamOffset @28, ExtraInfoOffset @32,
//!   ExtraInfoLength @36; the three offsets are relative to the entry;
//! - `FILE_LAYOUT_NAME_ENTRY` (relative to the previous name): NextNameOffset
//!   @0, Flags @4, ParentFileReferenceNumber u64 @8, FileNameLength @16,
//!   Reserved @20, FileName (UTF-16) @24;
//! - `STREAM_LAYOUT_ENTRY` (relative to the previous stream): Version @0,
//!   NextStreamOffset @4, Flags @8, ExtentInformationOffset @12,
//!   AllocationSize i64 @16, EndOfFile i64 @24, StreamInformationOffset @32,
//!   AttributeTypeCode @36, AttributeFlags @40, StreamIdentifierLength @44;
//! - `FILE_LAYOUT_INFO_ENTRY`: BasicInformation.LastWriteTime i64 @16.

use std::ops::Range;
use std::path::Path;

use crate::tree::raw_utf16;
use crate::{flags, Entry, NodeId, Tree, NONE};

/// File reference numbers keep the record in their low 48 bits.
pub const MASK48: u64 = (1 << 48) - 1;
/// The volume's root folder.
pub const ROOT_RECORD: u32 = 5;
/// Records below this one are NTFS's own files (`$MFT`, `$LogFile`...).
pub const FIRST_USER_RECORD: u32 = 16;
/// `$BadClus`: its `$Bad` stream is a sparse file as long as the volume.
pub const BADCLUS_RECORD: u32 = 8;
/// `$Extend`: holds `$UsnJrnl`, whose `$J` stream is sparse and logically
/// tens of gigabytes long while it keeps only its tail on disk.
pub const EXTEND_RECORD: u64 = 11;

pub const OUTPUT_HEADER: usize = 16;
pub const ENTRY_HEADER: usize = 40;
pub const NAME_HEADER: usize = 24;
pub const STREAM_HEADER: usize = 48;

pub const NAME_PRIMARY: u32 = 1;
pub const NAME_DOS: u32 = 2;

pub const STREAM_RESIDENT: u32 = 4;

pub const ATTR_DATA: u32 = 0x80;
pub const ATTR_INDEX_ALLOCATION: u32 = 0xA0;

pub const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
pub const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
pub const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
pub const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

pub const METADATA_NAME: &str = "$NTFS metadata";
pub const ORPHANS_NAME: &str = "$Orphans";

/// A buffer that does not hold what its offsets promise.
#[derive(Debug, PartialEq, Eq)]
pub struct Invalid(pub &'static str);

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..at.checked_add(8)?)?.try_into().ok()?))
}

/// FILETIME (100 ns since 1601) to Unix seconds, clamped to `u32`.
pub fn filetime_to_unix(ft: u64) -> u32 {
    const EPOCH_DIFF: u64 = 11_644_473_600;
    (ft / 10_000_000).saturating_sub(EPOCH_DIFF).min(u64::from(u32::MAX)) as u32
}

/// The names of one entry, as (parent record, byte range in the entry), DOS-only
/// 8.3 names skipped. False when the chain runs out of the entry.
pub fn layout_names(bytes: &[u8], mut offset: usize, names: &mut Vec<(u64, Range<usize>)>) -> bool {
    names.clear();
    while offset != 0 {
        let Some(prefix) = bytes.get(offset..offset + NAME_HEADER) else { return false };
        let next = u32_at(prefix, 0).unwrap_or(0) as usize;
        let flags = u32_at(prefix, 4).unwrap_or(0);
        let parent = u64_at(prefix, 8).unwrap_or(0) & MASK48;
        let length = u32_at(prefix, 16).unwrap_or(0) as usize;
        if length == 0 || !length.is_multiple_of(2) || offset + NAME_HEADER + length > bytes.len() {
            return false;
        }
        // A DOS-only 8.3 directory entry is the alternate spelling of a long name.
        if flags & NAME_DOS == 0 || flags & NAME_PRIMARY != 0 {
            names.push((parent, offset + NAME_HEADER..offset + NAME_HEADER + length));
        }
        if next == 0 {
            break;
        }
        if next < NAME_HEADER + length {
            return false;
        }
        offset += next;
    }
    true
}

/// Byte sizes of one entry's streams: `$DATA` streams (named ones included)
/// and the `$INDEX_ALLOCATION` of a folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Streams {
    pub data_size: u64,
    pub data_alloc: u64,
    pub index_alloc: u64,
}

/// The named stream holding a WOF-compressed file's (CompactOS, `compact
/// /exe`) clusters; the unnamed `$DATA` keeps the logical length.
pub const WOF_STREAM: &str = "WofCompressedData";

/// Whether a stream identifier (UTF-16, `:name:$DATA` or `name`) is `name`.
fn names_stream(identifier: &[u8], name: &str) -> bool {
    let units: Vec<u16> = identifier.as_chunks::<2>().0.iter().map(|&u| u16::from_le_bytes(u)).collect();
    let id = String::from_utf16_lossy(&units);
    id.split(':').any(|part| part == name)
}

/// Resident streams live inside the MFT record and take no cluster of their
/// own, whatever AllocationSize says. A WOF-compressed file's stream adds its
/// clusters and not its length, which the unnamed stream already gives.
pub fn layout_streams(bytes: &[u8], mut offset: usize) -> Option<Streams> {
    let mut sums = Streams::default();
    while offset != 0 {
        let stream = bytes.get(offset..offset + STREAM_HEADER)?;
        let next = u32_at(stream, 4)? as usize;
        let flags = u32_at(stream, 8)?;
        let alloc = if flags & STREAM_RESIDENT != 0 { 0 } else { u64_at(stream, 16)? };
        let eof = u64_at(stream, 24)?;
        match u32_at(stream, 36)? {
            ATTR_DATA => {
                let id_len = u32_at(stream, 44)? as usize;
                // Only a WOF stream's name is read: most streams are unnamed.
                let wof = id_len >= 2 * WOF_STREAM.len()
                    && names_stream(bytes.get(offset + STREAM_HEADER..offset + STREAM_HEADER + id_len)?, WOF_STREAM);
                if !wof {
                    sums.data_size += eof;
                }
                sums.data_alloc += alloc;
            }
            ATTR_INDEX_ALLOCATION => sums.index_alloc += alloc,
            _ => {}
        }
        if next == 0 {
            break;
        }
        if next < STREAM_HEADER {
            return None;
        }
        offset += next;
    }
    Some(sums)
}

/// Builds the tree from successive output buffers.
pub struct Layout {
    tree: Tree,
    /// Record number to the node of that folder; records are dense.
    dirs: Vec<NodeId>,
    /// Until `finish`, every node's `parent` holds its parent's record
    /// number; NTFS's own files (records below 16) are also listed here.
    system: Vec<NodeId>,
    names: Vec<(u64, Range<usize>)>,
    name: String,
    /// Entries read, records without any name skipped.
    pub entries: u64,
    pub nameless: u64,
    /// Nodes pushed so far, for live progress: files and links, folders,
    /// logical bytes.
    pub files: u64,
    pub folders: u64,
    pub bytes: u64,
}

impl Layout {
    /// `records`: the MFT's record count, a capacity hint (0 when unknown).
    pub fn new(root: &Path, records: usize) -> Self {
        let mut dirs = Vec::with_capacity(records);
        dirs.resize(ROOT_RECORD as usize + 1, NONE);
        dirs[ROOT_RECORD as usize] = 0;
        Layout {
            // Names average about 40 bytes on a Windows volume (WinSxS); pages
            // reserved and never written cost no memory, `finish` trims the rest.
            tree: Tree::with_capacity(root, records + records / 8, records * 40),
            dirs,
            system: Vec::new(),
            names: Vec::new(),
            name: String::new(),
            entries: 0,
            nameless: 0,
            files: 0,
            folders: 0,
            bytes: 0,
        }
    }

    /// Reads one output buffer; returns how many file entries it held (0:
    /// the enumeration is over).
    pub fn feed(&mut self, bytes: &[u8]) -> Result<u32, Invalid> {
        let count = u32_at(bytes, 0).ok_or(Invalid("short output header"))?;
        let first = u32_at(bytes, 4).ok_or(Invalid("short output header"))? as usize;
        if count == 0 {
            return Ok(0);
        }
        if first < OUTPUT_HEADER {
            return Err(Invalid("first entry inside the header"));
        }
        let mut offset = first;
        for i in 0..count {
            let head = bytes.get(offset..offset + ENTRY_HEADER).ok_or(Invalid("entry past the buffer"))?;
            let next = u32_at(head, 4).unwrap_or(0) as usize;
            if i + 1 < count && next < ENTRY_HEADER {
                return Err(Invalid("entries overlap"));
            }
            let end = if next == 0 { bytes.len() } else { offset + next };
            let entry = bytes.get(offset..end).ok_or(Invalid("entry past the buffer"))?;
            self.entry(entry)?;
            offset += next;
        }
        Ok(count)
    }

    fn entry(&mut self, bytes: &[u8]) -> Result<(), Invalid> {
        let attrs = u32_at(bytes, 12).unwrap_or(0);
        let rec = u64_at(bytes, 16).unwrap_or(0) & MASK48;
        let rec = u32::try_from(rec).map_err(|_| Invalid("record number past 2^32"))?;
        let first_name = u32_at(bytes, 24).unwrap_or(0) as usize;
        let first_stream = u32_at(bytes, 28).unwrap_or(0) as usize;
        let extra = u32_at(bytes, 32).unwrap_or(0) as usize;
        let modified = if extra != 0 { u64_at(bytes, extra + 16).map_or(0, filetime_to_unix) } else { 0 };
        let streams = layout_streams(bytes, first_stream).ok_or(Invalid("stream past the entry"))?;
        let mut names = std::mem::take(&mut self.names);
        if rec != ROOT_RECORD && !layout_names(bytes, first_name, &mut names) {
            self.names = names;
            return Err(Invalid("name past the entry"));
        }
        let listed = names.iter().map(|(parent, range)| (*parent, &bytes[range.clone()]));
        self.record(rec, attrs, modified, streams, listed);
        self.names = names;
        Ok(())
    }

    /// Adds one file record, whichever reader found it: its attributes
    /// (`FILE_ATTRIBUTE_*`, DIRECTORY included), last write time (Unix
    /// seconds), stream sums and names as (parent reference, UTF-16LE
    /// bytes), DOS-only names already left out. The first name gets the
    /// bytes, the others are hard links.
    pub fn record<'a>(&mut self, rec: u32, attrs: u32, modified: u32, streams: Streams, names: impl Iterator<Item = (u64, &'a [u8])>) {
        self.entries += 1;
        let is_dir = attrs & FILE_ATTRIBUTE_DIRECTORY != 0;
        if rec == ROOT_RECORD {
            let root = self.tree.node_mut(0);
            root.size = streams.data_size;
            root.alloc = streams.index_alloc + streams.data_alloc;
            root.modified = modified;
            return;
        }
        let mut names = names.peekable();
        let mut entry = Entry { modified, ..Default::default() };
        if attrs & FILE_ATTRIBUTE_HIDDEN != 0 {
            entry.flags |= flags::HIDDEN;
        }
        if attrs & FILE_ATTRIBUTE_SYSTEM != 0 {
            entry.flags |= flags::SYSTEM;
        }
        if attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            entry.flags |= flags::REPARSE;
        }
        if is_dir {
            entry.flags |= flags::DIR;
            // A folder's own bytes: its index and any named stream on it.
            entry.size = streams.data_size;
            entry.alloc = streams.index_alloc + streams.data_alloc;
        } else {
            // NTFS's own sparse files report their clusters, not their length.
            let sparse_metadata = rec == BADCLUS_RECORD || names.peek().is_some_and(|(parent, _)| parent & MASK48 == EXTEND_RECORD);
            entry.size = if sparse_metadata { streams.data_alloc } else { streams.data_size };
            entry.alloc = streams.data_alloc;
        }
        if names.peek().is_none() {
            self.nameless += 1;
            if entry.size != 0 || entry.alloc != 0 {
                // In use, holding bytes, with no name: keep the bytes visible.
                self.push(rec, NONE, &format!("#{rec}"), entry);
            }
            return;
        }
        for (i, (parent, utf16)) in names.enumerate() {
            self.name.clear();
            let units = utf16.as_chunks::<2>().0.iter().map(|&u| u16::from_le_bytes(u));
            let mut lossy = false;
            self.name.extend(char::decode_utf16(units).map(|c| {
                c.unwrap_or_else(|_| {
                    lossy = true;
                    char::REPLACEMENT_CHARACTER
                })
            }));
            let mut e = entry;
            if i > 0 {
                // Hard links: the first name holds the bytes.
                e.flags |= flags::LINK;
                e.size = 0;
                e.alloc = 0;
            }
            let parent = u32::try_from(parent & MASK48).unwrap_or(NONE);
            let name = std::mem::take(&mut self.name);
            let id = self.push(rec, parent, &name, e);
            self.name = name;
            if lossy {
                let units: Vec<u16> = utf16.as_chunks::<2>().0.iter().map(|&u| u16::from_le_bytes(u)).collect();
                if let Some(raw) = raw_utf16(&units) {
                    self.tree.set_raw_name(id, raw);
                }
            }
            if is_dir && i == 0 {
                if self.dirs.len() <= rec as usize {
                    self.dirs.resize(rec as usize + 1, NONE);
                }
                self.dirs[rec as usize] = id;
            }
        }
    }

    fn push(&mut self, rec: u32, parent_rec: u32, name: &str, entry: Entry) -> NodeId {
        let id = self.tree.push(parent_rec, name, entry);
        if rec < FIRST_USER_RECORD {
            self.system.push(id);
        }
        if entry.flags & flags::DIR != 0 {
            self.folders += 1;
        } else {
            self.files += 1;
            self.bytes += entry.size;
        }
        id
    }

    /// Links every node to its folder; NTFS's own files go under
    /// `$NTFS metadata`, names whose folder was not found under `$Orphans`.
    /// Does not call [`Tree::finish`].
    pub fn finish(mut self) -> Tree {
        let synthetic = Entry { flags: flags::DIR | flags::SYNTHETIC, ..Default::default() };
        let last = self.tree.len() as NodeId;
        let mut orphans = NONE;
        let mut system = self.system.iter().peekable();
        let mut metadata_kids = Vec::new();
        for id in 1..last {
            let parent = self.tree.node(id).parent;
            let found = self.dirs.get(parent as usize).copied().unwrap_or(NONE);
            if system.next_if_eq(&&id).is_some() && (parent == ROOT_RECORD || found == NONE) {
                metadata_kids.push(id);
                continue;
            }
            let to = if found == NONE || found == id {
                if orphans == NONE {
                    orphans = self.tree.push(0, ORPHANS_NAME, synthetic);
                }
                orphans
            } else {
                found
            };
            self.tree.set_parent(id, to);
        }
        if !metadata_kids.is_empty() {
            let metadata = self.tree.push(0, METADATA_NAME, synthetic);
            for id in metadata_kids {
                self.tree.set_parent(id, metadata);
            }
        }
        self.tree
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub struct Name<'a> {
        pub parent: u64,
        pub flags: u32,
        pub name: &'a str,
    }

    pub struct Stream {
        pub kind: u32,
        pub flags: u32,
        pub alloc: u64,
        pub eof: u64,
        pub name: &'static str,
    }

    pub struct File<'a> {
        pub frn: u64,
        pub attrs: u32,
        pub names: Vec<Name<'a>>,
        pub streams: Vec<Stream>,
        pub write_time: Option<u64>,
    }

    /// One output buffer as the FSCTL lays it out.
    pub fn buffer(files: &[File]) -> Vec<u8> {
        let mut out = vec![0u8; OUTPUT_HEADER];
        out[0..4].copy_from_slice(&(files.len() as u32).to_le_bytes());
        out[4..8].copy_from_slice(&(OUTPUT_HEADER as u32).to_le_bytes());
        let mut previous: Option<usize> = None;
        for file in files {
            let start = out.len();
            if let Some(p) = previous {
                let next = (start - p) as u32;
                out[p + 4..p + 8].copy_from_slice(&next.to_le_bytes());
            }
            previous = Some(start);
            let mut e = vec![0u8; ENTRY_HEADER];
            e[0..4].copy_from_slice(&1u32.to_le_bytes());
            e[12..16].copy_from_slice(&file.attrs.to_le_bytes());
            e[16..24].copy_from_slice(&file.frn.to_le_bytes());
            // Names.
            let mut last: Option<usize> = None;
            for (i, n) in file.names.iter().enumerate() {
                while !e.len().is_multiple_of(8) {
                    e.push(0);
                }
                let at = e.len();
                if i == 0 {
                    e[24..28].copy_from_slice(&(at as u32).to_le_bytes());
                }
                if let Some(l) = last {
                    e[l..l + 4].copy_from_slice(&((at - l) as u32).to_le_bytes());
                }
                last = Some(at);
                let units: Vec<u16> = n.name.encode_utf16().collect();
                let mut h = vec![0u8; NAME_HEADER];
                h[4..8].copy_from_slice(&n.flags.to_le_bytes());
                h[8..16].copy_from_slice(&(n.parent | (7 << 48)).to_le_bytes());
                h[16..20].copy_from_slice(&((units.len() * 2) as u32).to_le_bytes());
                e.extend_from_slice(&h);
                for u in units {
                    e.extend_from_slice(&u.to_le_bytes());
                }
            }
            // Streams.
            let mut last: Option<usize> = None;
            for (i, s) in file.streams.iter().enumerate() {
                while !e.len().is_multiple_of(8) {
                    e.push(0);
                }
                let at = e.len();
                if i == 0 {
                    e[28..32].copy_from_slice(&(at as u32).to_le_bytes());
                }
                if let Some(l) = last {
                    e[l + 4..l + 8].copy_from_slice(&((at - l) as u32).to_le_bytes());
                }
                last = Some(at);
                let id: Vec<u16> = format!(":{}:$DATA", s.name).encode_utf16().collect();
                let mut h = vec![0u8; STREAM_HEADER];
                h[8..12].copy_from_slice(&s.flags.to_le_bytes());
                h[16..24].copy_from_slice(&s.alloc.to_le_bytes());
                h[24..32].copy_from_slice(&s.eof.to_le_bytes());
                h[36..40].copy_from_slice(&s.kind.to_le_bytes());
                h[44..48].copy_from_slice(&((id.len() * 2) as u32).to_le_bytes());
                e.extend_from_slice(&h);
                for u in id {
                    e.extend_from_slice(&u.to_le_bytes());
                }
            }
            if let Some(t) = file.write_time {
                while !e.len().is_multiple_of(8) {
                    e.push(0);
                }
                let at = e.len();
                e[32..36].copy_from_slice(&(at as u32).to_le_bytes());
                e[36..40].copy_from_slice(&64u32.to_le_bytes());
                let mut info = vec![0u8; 64];
                info[16..24].copy_from_slice(&t.to_le_bytes());
                e.extend_from_slice(&info);
            }
            while !e.len().is_multiple_of(8) {
                e.push(0);
            }
            out.extend_from_slice(&e);
        }
        out
    }

    fn name(parent: u64, name: &str) -> Name<'_> {
        Name { parent, flags: NAME_PRIMARY, name }
    }
    fn data(eof: u64, alloc: u64) -> Stream {
        Stream { kind: ATTR_DATA, flags: 0, alloc, eof, name: "" }
    }
    fn dir(frn: u64, parent: u64, n: &str, index: u64) -> File<'_> {
        File {
            frn,
            attrs: FILE_ATTRIBUTE_DIRECTORY,
            names: vec![name(parent, n)],
            streams: vec![
                Stream { kind: 0x90, flags: STREAM_RESIDENT, alloc: 56, eof: 56, name: "$I30" },
                Stream { kind: ATTR_INDEX_ALLOCATION, flags: 0, alloc: index, eof: index, name: "$I30" },
            ],
            write_time: None,
        }
    }
    fn file<'a>(frn: u64, names: Vec<Name<'a>>, streams: Vec<Stream>) -> File<'a> {
        File { frn, attrs: 0x20, names, streams, write_time: None }
    }

    fn find(t: &Tree, parent: NodeId, n: &str) -> NodeId {
        *t.children(parent).iter().find(|&&k| t.name(k) == n).unwrap_or_else(|| panic!("{n} not under {}", t.name(parent)))
    }

    #[test]
    fn builds_a_volume_from_two_buffers_children_first() {
        // 2020-01-01T00:00:00Z as FILETIME.
        let t2020 = (1_577_836_800 + 11_644_473_600) * 10_000_000;
        let first = buffer(&[
            // A file before its folder, with a named stream and a DOS alias.
            File {
                frn: 40 | (3 << 48),
                attrs: 0x20 | FILE_ATTRIBUTE_HIDDEN,
                names: vec![
                    Name { parent: 30, flags: NAME_DOS, name: "LONGNA~1.TXT" },
                    Name { parent: 30, flags: NAME_PRIMARY, name: "long name.txt" },
                ],
                streams: vec![data(5000, 8192), Stream { kind: ATTR_DATA, flags: 0, alloc: 4096, eof: 100, name: "Zone.Identifier" }],
                write_time: Some(t2020),
            },
            // Resident: no cluster.
            file(41, vec![name(30, "tiny")], vec![Stream { kind: ATTR_DATA, flags: STREAM_RESIDENT, alloc: 16, eof: 10, name: "" }]),
            // A hard link in two folders.
            file(42, vec![name(30, "a.dll"), name(31, "b.dll")], vec![data(10_000, 12_288)]),
            // WOF-compressed: the logical length, the compressed clusters.
            file(
                43,
                vec![name(5, "wof.exe")],
                vec![data(50_000, 0), Stream { kind: ATTR_DATA, flags: 0, alloc: 20_480, eof: 19_000, name: "WofCompressedData" }],
            ),
            // `$BadClus:$Bad`, as long as the volume and sparse.
            file(8, vec![name(5, "$BadClus")], vec![data(0, 0), Stream { kind: ATTR_DATA, flags: 0, alloc: 0, eof: 1 << 40, name: "$Bad" }]),
        ]);
        let second = buffer(&[
            dir(5, 5, ".", 4096),
            File { frn: 0, attrs: 0x6, names: vec![name(5, "$MFT")], streams: vec![data(1 << 20, 1 << 20)], write_time: None },
            dir(11, 5, "$Extend", 0),
            // `$UsnJrnl:$J` is sparse: its length runs far past its clusters.
            file(25, vec![name(11, "$UsnJrnl")], vec![data(1 << 40, 4096)]),
            dir(30, 5, "Docs", 8192),
            dir(31, 30, "Sub", 0),
            // Its folder 99 does not exist.
            file(50, vec![name(99, "lost.bin")], vec![data(7, 4096)]),
            // A junction: a reparse folder.
            File { frn: 51, attrs: FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT, names: vec![name(5, "Link")], streams: vec![], write_time: None },
        ]);
        let mut layout = Layout::new(Path::new("C:\\"), 0);
        assert_eq!(layout.feed(&first), Ok(5));
        assert_eq!(layout.feed(&second), Ok(8));
        assert_eq!(layout.feed(&buffer(&[])), Ok(0));
        // Long name, tiny, a.dll, b.dll, wof.exe, $BadClus, $MFT, $UsnJrnl, lost.bin.
        assert_eq!((layout.files, layout.folders), (9, 4));
        assert_eq!(layout.bytes, 5100 + 10 + 10_000 + 50_000 + (1 << 20) + 4096 + 7);
        let mut t = layout.finish();
        t.finish();

        let docs = find(&t, 0, "Docs");
        let long = find(&t, docs, "long name.txt");
        let n = t.node(long);
        assert_eq!((n.size, n.alloc, n.modified), (5100, 12_288, 1_577_836_800));
        assert_ne!(n.flags & flags::HIDDEN, 0);
        assert!(t.children(docs).iter().all(|&k| t.name(k) != "LONGNA~1.TXT"));
        let tiny = t.node(find(&t, docs, "tiny"));
        assert_eq!((tiny.size, tiny.alloc), (10, 0));
        let a = t.node(find(&t, docs, "a.dll"));
        let sub = find(&t, docs, "Sub");
        let b = t.node(find(&t, sub, "b.dll"));
        assert_eq!((a.size, a.flags & flags::LINK), (10_000, 0));
        assert_eq!((b.size, b.alloc, b.flags & flags::LINK), (0, 0, flags::LINK));
        // Folder's own index allocation plus its subtree.
        assert_eq!(t.node(docs).alloc, 8192 + 12_288 + 12_288);

        let meta = find(&t, 0, METADATA_NAME);
        assert_eq!(t.node(meta).flags, flags::DIR | flags::SYNTHETIC);
        let mft = find(&t, meta, "$MFT");
        assert_ne!(t.node(mft).flags & flags::SYSTEM, 0);
        let extend = find(&t, meta, "$Extend");
        let journal = t.node(find(&t, extend, "$UsnJrnl"));
        assert_eq!((journal.size, journal.alloc), (4096, 4096));

        let orphans = find(&t, 0, ORPHANS_NAME);
        assert_eq!(t.node(orphans).flags & flags::SYNTHETIC, flags::SYNTHETIC);
        find(&t, orphans, "lost.bin");
        let link = t.node(find(&t, 0, "Link"));
        assert_eq!(link.flags & (flags::DIR | flags::REPARSE), flags::DIR | flags::REPARSE);

        let wof = t.node(find(&t, 0, "wof.exe"));
        assert_eq!((wof.size, wof.alloc), (50_000, 20_480));
        let bad = t.node(find(&t, meta, "$BadClus"));
        assert_eq!((bad.size, bad.alloc), (0, 0));

        let root = t.node(0);
        assert_eq!(root.size, 5100 + 10 + 10_000 + (1 << 20) + 4096 + 7 + 50_000);
        assert_eq!(root.alloc, 4096 + 12_288 + 12_288 + (1 << 20) + 4096 + 8192 + 4096 + 20_480);
        // long name.txt, tiny, a.dll, b.dll, $MFT, $UsnJrnl, lost.bin, wof.exe, $BadClus.
        assert_eq!(root.files, 9);
    }

    #[test]
    fn rejects_offsets_past_the_buffer() {
        let mut bytes = buffer(&[file(40, vec![name(5, "x")], vec![data(1, 4096)])]);
        let mut layout = Layout::new(Path::new("C:\\"), 0);
        // FirstNameOffset far past the entry.
        bytes[OUTPUT_HEADER + 24..OUTPUT_HEADER + 28].copy_from_slice(&4000u32.to_le_bytes());
        assert!(layout.feed(&bytes).is_err());
        // Two entries announced, one present.
        let mut bytes = buffer(&[file(40, vec![name(5, "x")], vec![])]);
        bytes[0..4].copy_from_slice(&2u32.to_le_bytes());
        assert!(layout.feed(&bytes).is_err());
        // A truncated header.
        assert!(layout.feed(&[1, 0, 0]).is_err());
        // A stream chain pointing backwards past its header.
        let mut bytes = buffer(&[file(40, vec![name(5, "x")], vec![data(1, 1), data(2, 2)])]);
        let stream = OUTPUT_HEADER + u32_at(&bytes, OUTPUT_HEADER + 28).unwrap() as usize;
        bytes[stream + 4..stream + 8].copy_from_slice(&8u32.to_le_bytes());
        assert!(layout.feed(&bytes).is_err());
    }

    #[test]
    fn names_skip_dos_only_entries_and_keep_primary_dos_ones() {
        let bytes = buffer(&[file(
            40,
            vec![
                Name { parent: 5, flags: NAME_DOS, name: "AB~1" },
                Name { parent: 5, flags: NAME_DOS | NAME_PRIMARY, name: "ab" },
                Name { parent: 6, flags: 0, name: "posix-link" },
            ],
            vec![],
        )]);
        let entry = &bytes[OUTPUT_HEADER..];
        let mut names = Vec::new();
        assert!(layout_names(entry, u32_at(entry, 24).unwrap() as usize, &mut names));
        let parents: Vec<u64> = names.iter().map(|n| n.0).collect();
        assert_eq!(parents, [5, 6]);
    }

    #[test]
    fn filetime_converts_and_clamps() {
        assert_eq!(filetime_to_unix(0), 0);
        assert_eq!(filetime_to_unix(116_444_736_000_000_000), 0);
        assert_eq!(filetime_to_unix(116_444_736_000_000_000 + 10_000_000), 1);
        assert_eq!(filetime_to_unix(u64::MAX), u32::MAX);
    }

    #[test]
    fn named_streams_on_folders_count_with_their_index() {
        let mut layout = Layout::new(Path::new("C:\\"), 0);
        let utf16 = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        let root = Streams { data_size: 100, data_alloc: 4096, index_alloc: 8192 };
        layout.record(ROOT_RECORD, FILE_ATTRIBUTE_DIRECTORY, 0, root, std::iter::empty());
        let docs = Streams { data_size: 26, data_alloc: 0, index_alloc: 4096 };
        let name = utf16("Docs");
        layout.record(40, FILE_ATTRIBUTE_DIRECTORY, 0, docs, std::iter::once((u64::from(ROOT_RECORD), &name[..])));
        let mut t = layout.finish();
        t.finish();
        let docs = t.children(0)[0];
        assert_eq!((t.node(docs).size, t.node(docs).alloc), (26, 4096));
        assert_eq!((t.node(0).size, t.node(0).alloc), (126, 8192 + 4096 + 4096));
        assert_eq!(layout_streams_test_folder(), (26, 4096 + 512));
    }

    /// A folder entry from the FSCTL: the stream sums reach `record`.
    fn layout_streams_test_folder() -> (u64, u64) {
        let folder = File {
            frn: 40,
            attrs: FILE_ATTRIBUTE_DIRECTORY,
            names: vec![Name { parent: u64::from(ROOT_RECORD), flags: NAME_PRIMARY, name: "Docs" }],
            streams: vec![
                Stream { kind: ATTR_INDEX_ALLOCATION, flags: 0, alloc: 4096, eof: 4096, name: "$I30" },
                Stream { kind: ATTR_DATA, flags: 0, alloc: 512, eof: 26, name: "Zone.Identifier" },
            ],
            write_time: None,
        };
        let mut layout = Layout::new(Path::new("C:\\"), 0);
        layout.feed(&buffer(&[folder])).unwrap();
        let mut t = layout.finish();
        t.finish();
        let docs = t.children(0)[0];
        (t.node(docs).size, t.node(docs).alloc)
    }

    #[cfg(unix)]
    #[test]
    fn a_lone_surrogate_name_keeps_its_units_in_the_path() {
        use std::os::unix::ffi::OsStrExt;
        let mut layout = Layout::new(Path::new("/v"), 0);
        layout.record(ROOT_RECORD, FILE_ATTRIBUTE_DIRECTORY, 0, Streams::default(), std::iter::empty());
        let bytes: Vec<u8> = [u16::from(b'x'), 0xdc00].iter().flat_map(|u| u.to_le_bytes()).collect();
        let fine: Vec<u8> = "y".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let data = Streams { data_size: 1, data_alloc: 4096, index_alloc: 0 };
        layout.record(40, 0, 0, data, std::iter::once((u64::from(ROOT_RECORD), &bytes[..])));
        layout.record(41, 0, 0, data, std::iter::once((u64::from(ROOT_RECORD), &fine[..])));
        let mut t = layout.finish();
        t.finish();
        let kids = t.children(0);
        let x = *kids.iter().find(|&&k| t.name(k) == "x\u{fffd}").unwrap();
        let y = *kids.iter().find(|&&k| t.name(k) == "y").unwrap();
        // WTF-8 off Windows; on Windows the same units through `from_wide`.
        assert_eq!(t.path(x).as_os_str().as_bytes(), b"/v/x\xed\xb0\x80");
        assert_eq!(t.path(y), Path::new("/v/y"));
    }
}

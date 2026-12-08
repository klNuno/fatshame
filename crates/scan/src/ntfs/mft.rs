//! The MFT engine: reads `$MFT` straight off the volume in large chunks,
//! applies the update-sequence fixups and parses the FILE records itself,
//! then builds the tree with the layout engine's rules ([`Layout::record`]).
//! The record parser is plain byte parsing, so it builds and is tested on
//! every OS; only the reads are Windows code.
//!
//! FILE record (offsets in bytes): "FILE" @0, update sequence offset u16 @4
//! and count u16 @6, first attribute u16 @20, flags u16 @22 (1 in use, 2
//! folder), bytes in use u32 @24, base record reference u64 @32 (0: this is
//! a base record).
//!
//! Attribute header: type u32 @0 (0xFFFFFFFF ends the list), length u32 @4,
//! non-resident u8 @8, name length u8 @9 (UTF-16 units), name offset u16
//! @10, flags u16 @12 (1 compressed, 0x8000 sparse). Resident: value length
//! u32 @16, value offset u16 @20. Non-resident: lowest VCN u64 @16, run
//! list offset u16 @32, allocated u64 @40, data size u64 @48, total
//! allocated u64 @64 (compressed or sparse only); the sizes are only valid
//! in the piece whose lowest VCN is 0.
//!
//! Attributes of a big or many-named file may sit in extension records
//! listed by its `$ATTRIBUTE_LIST`. Each extension record names its base
//! record in its header, so the parser groups records by base and never
//! reads the list itself (which may be non-resident).

use std::ops::Range;
use std::path::Path;

use super::layout::{
    filetime_to_unix, Layout, Streams, ATTR_DATA, ATTR_INDEX_ALLOCATION, FILE_ATTRIBUTE_DIRECTORY, MASK48, WOF_STREAM,
};
use crate::Tree;

pub const ATTR_STANDARD_INFORMATION: u32 = 0x10;
pub const ATTR_ATTRIBUTE_LIST: u32 = 0x20;
pub const ATTR_FILE_NAME: u32 = 0x30;
const ATTR_END: u32 = 0xFFFF_FFFF;

/// The update sequence protects every 512 bytes, whatever the sector size.
const FIXUP_STRIDE: usize = 512;
const RECORD_IN_USE: u16 = 1;
const RECORD_IS_FOLDER: u16 = 2;
const ATTR_COMPRESSED: u16 = 0x0001;
const ATTR_SPARSE: u16 = 0x8000;
/// `$FILE_NAME` namespace of a DOS-only 8.3 alias.
const NAMESPACE_DOS: u8 = 2;

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at.checked_add(8)?)?.try_into().ok()?))
}

/// Puts back the two bytes the update sequence replaced at the end of each
/// 512-byte stride. False for anything but a whole, untorn FILE record.
pub fn fixup(record: &mut [u8]) -> bool {
    if record.len() < 48 || &record[..4] != b"FILE" {
        return false;
    }
    let (Some(usa), Some(count)) = (u16_at(record, 4), u16_at(record, 6)) else { return false };
    let (usa, count) = (usa as usize, count as usize);
    if count < 2 || (count - 1) * FIXUP_STRIDE != record.len() || usa + 2 * count > FIXUP_STRIDE - 2 {
        return false;
    }
    let usn = [record[usa], record[usa + 1]];
    for i in 1..count {
        let end = i * FIXUP_STRIDE;
        if record[end - 2..end] != usn {
            return false;
        }
        record[end - 2] = record[usa + 2 * i];
        record[end - 1] = record[usa + 2 * i + 1];
    }
    true
}

/// What one in-use FILE record holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Record {
    pub rec: u32,
    /// The record this one belongs to; itself for a base record.
    pub base: u32,
    /// `FILE_ATTRIBUTE_*` from `$STANDARD_INFORMATION`, plus DIRECTORY from
    /// the record header.
    pub attrs: u32,
    pub modified: u32,
    pub streams: Streams,
    /// Has an `$ATTRIBUTE_LIST`: extension records hold more of it.
    pub has_list: bool,
    /// Its names: `Batch::names[first..first + count]`.
    pub first_name: u32,
    pub name_count: u32,
}

/// One name: parent reference and the UTF-16LE bytes in `Batch::text`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Name {
    pub parent: u64,
    pub start: u32,
    pub len: u32,
}

/// The records parsed from one chunk of the MFT.
#[derive(Debug, Default)]
pub struct Batch {
    pub records: Vec<Record>,
    pub names: Vec<Name>,
    pub text: Vec<u8>,
    /// Slots read that held no valid FILE record (never used, torn, "BAAD").
    pub invalid: u64,
    /// Record slots parsed, valid or not.
    pub seen: u64,
    /// In-use records whose fixups or attributes are broken.
    pub damaged: Vec<u32>,
}

impl Batch {
    pub fn names_of<'s>(&'s self, r: &Record) -> impl Iterator<Item = (u64, &'s [u8])> + use<'s> {
        self.names[r.first_name as usize..(r.first_name + r.name_count) as usize]
            .iter()
            .map(|n| (n.parent, &self.text[n.start as usize..(n.start + n.len) as usize]))
    }

    /// Parses `chunk`, consecutive records of `record_size` bytes from
    /// record `first` on. The fixups are applied in place.
    pub fn parse(&mut self, first: u64, chunk: &mut [u8], record_size: usize) {
        for (i, record) in chunk.chunks_exact_mut(record_size).enumerate() {
            let Ok(rec) = u32::try_from(first + i as u64) else { break };
            self.seen += 1;
            // The header sits in the first sector, whole even when torn.
            let in_use = matches!(&record[..4], b"FILE" | b"BAAD") && u16_at(record, 22).is_some_and(|f| f & RECORD_IN_USE != 0);
            if !fixup(record) || self.record(rec, record).is_none() {
                self.invalid += 1;
                if in_use {
                    self.damaged.push(rec);
                }
            }
        }
    }

    /// `None` for a damaged record; `Some` also for a free one, skipped.
    fn record(&mut self, rec: u32, b: &[u8]) -> Option<()> {
        let flags = u16_at(b, 22)?;
        if flags & RECORD_IN_USE == 0 {
            return Some(());
        }
        let base = u32::try_from(u64_at(b, 32)? & MASK48).ok()?;
        let used = (u32_at(b, 24)? as usize).min(b.len());
        let mut at = u16_at(b, 20)? as usize;
        let mut r = Record {
            rec,
            base: if base == 0 { rec } else { base },
            attrs: if flags & RECORD_IS_FOLDER != 0 { FILE_ATTRIBUTE_DIRECTORY } else { 0 },
            first_name: self.names.len() as u32,
            ..Default::default()
        };
        let (names, text) = (self.names.len(), self.text.len());
        while at + 16 <= used {
            let kind = u32_at(b, at)?;
            if kind == ATTR_END {
                break;
            }
            let len = u32_at(b, at + 4)? as usize;
            // An attribute that overruns the record damages it whole: what
            // came before it may be all that is left of the file.
            if len < 16 || at + len > used || self.attribute(&mut r, kind, &b[at..at + len]).is_none() {
                self.names.truncate(names);
                self.text.truncate(text);
                return None;
            }
            at += len;
        }
        r.name_count = self.names.len() as u32 - r.first_name;
        self.records.push(r);
        Some(())
    }

    fn attribute(&mut self, r: &mut Record, kind: u32, a: &[u8]) -> Option<()> {
        let non_resident = a[8] != 0;
        let resident_value = || -> Option<&[u8]> {
            let len = u32_at(a, 16)? as usize;
            let at = u16_at(a, 20)? as usize;
            a.get(at..at.checked_add(len)?)
        };
        match kind {
            ATTR_STANDARD_INFORMATION if !non_resident => {
                let v = resident_value()?;
                r.modified = u64_at(v, 8).map_or(0, filetime_to_unix);
                // The low word: the high bits are NTFS's own (index present...).
                r.attrs |= u32_at(v, 32).unwrap_or(0) & 0xFFFF & !FILE_ATTRIBUTE_DIRECTORY;
            }
            ATTR_ATTRIBUTE_LIST => r.has_list = true,
            ATTR_FILE_NAME if !non_resident => {
                let v = resident_value()?;
                let parent = u64_at(v, 0)? & MASK48;
                let units = *v.get(64)? as usize;
                if *v.get(65)? != NAMESPACE_DOS && units > 0 {
                    let name = v.get(66..66 + 2 * units)?;
                    let start = self.text.len() as u32;
                    self.text.extend_from_slice(name);
                    self.names.push(Name { parent, start, len: name.len() as u32 });
                }
            }
            ATTR_DATA => {
                let (size, mut alloc) = sizes(a, non_resident)?;
                // `$BadClus:$Bad` spans the volume in sparse runs without the
                // sparse flag: only its runs on disk hold clusters.
                if non_resident && alloc != 0 && attribute_named(a, "$Bad")? {
                    let runs = runlist(a.get(u16_at(a, 32)? as usize..)?, 0)?;
                    let total: u64 = runs.iter().map(|e| e.len).sum();
                    let backed: u64 = runs.iter().filter(|e| e.lcn.is_some()).map(|e| e.len).sum();
                    alloc = if total == 0 { 0 } else { (u128::from(alloc) * u128::from(backed) / u128::from(total)) as u64 };
                }
                // A WOF file's clusters live in this stream; the unnamed one
                // already gives the length.
                if !attribute_named(a, WOF_STREAM)? {
                    r.streams.data_size += size;
                }
                r.streams.data_alloc += alloc;
            }
            ATTR_INDEX_ALLOCATION if non_resident => r.streams.index_alloc += sizes(a, true)?.1,
            _ => {}
        }
        Some(())
    }
}

/// (length, clusters on disk in bytes) of a stream attribute. Resident:
/// inside the record, no cluster. Non-resident pieces after the first add
/// nothing. Compressed and sparse streams count their allocated clusters.
fn sizes(a: &[u8], non_resident: bool) -> Option<(u64, u64)> {
    if !non_resident {
        return Some((u64::from(u32_at(a, 16)?), 0));
    }
    if u64_at(a, 16)? != 0 {
        return Some((0, 0));
    }
    let flags = u16_at(a, 12)?;
    let alloc = if flags & (ATTR_COMPRESSED | ATTR_SPARSE) != 0 && a.len() >= 72 { u64_at(a, 64)? } else { u64_at(a, 40)? };
    Some((u64_at(a, 48)?, alloc))
}

fn attribute_name(a: &[u8]) -> Option<&[u8]> {
    let units = a[9] as usize;
    let at = u16_at(a, 10)? as usize;
    a.get(at..at + 2 * units)
}

fn attribute_named(a: &[u8], name: &str) -> Option<bool> {
    let raw = attribute_name(a)?;
    Some(raw.len() == 2 * name.len() && raw.as_chunks::<2>().0.iter().map(|&u| u16::from_le_bytes(u)).eq(name.encode_utf16()))
}

/// Builds the tree from batches in any order: records complete on their
/// own go straight to the [`Layout`], the others wait for their pieces.
pub struct Mft {
    pub layout: Layout,
    /// Extension records and bases with an attribute list.
    deferred: Batch,
    pub invalid: u64,
    /// Record slots that came back from the readers.
    pub seen: u64,
    damaged: Vec<u32>,
}

impl Mft {
    pub fn new(root: &Path, records: usize) -> Self {
        Mft { layout: Layout::new(root, records), deferred: Batch::default(), invalid: 0, seen: 0, damaged: Vec::new() }
    }

    /// `Err` unless every one of the `expected` valid records was read and
    /// no in-use one is damaged: a partial MFT must not pass for a whole
    /// scan.
    pub fn check_read(&self, expected: u64) -> Result<(), String> {
        if self.seen < expected {
            return Err(format!("$MFT read {} of {expected} records", self.seen));
        }
        if let Some(first) = self.damaged.iter().min() {
            return Err(format!("{} in-use $MFT records are damaged, the first is record {first}", self.damaged.len()));
        }
        Ok(())
    }

    pub fn add(&mut self, batch: &Batch) {
        self.invalid += batch.invalid;
        self.seen += batch.seen;
        self.damaged.extend_from_slice(&batch.damaged);
        for r in &batch.records {
            if r.base == r.rec && !r.has_list {
                self.layout.record(r.rec, r.attrs, r.modified, r.streams, batch.names_of(r));
                continue;
            }
            let d = &mut self.deferred;
            let mut copy = *r;
            copy.first_name = d.names.len() as u32;
            for (parent, utf16) in batch.names_of(r) {
                let start = d.text.len() as u32;
                d.text.extend_from_slice(utf16);
                d.names.push(Name { parent, start, len: utf16.len() as u32 });
            }
            d.records.push(copy);
        }
    }

    /// Joins every base record with its extensions (names: the base's
    /// first, then by record number; streams summed), then links the tree.
    /// Extensions whose base is not in use are dropped. Does not call
    /// [`Tree::finish`].
    pub fn finish(mut self) -> Tree {
        let d = std::mem::take(&mut self.deferred);
        let mut order: Vec<&Record> = d.records.iter().collect();
        order.sort_unstable_by_key(|r| (r.base, r.rec != r.base, r.rec));
        for group in order.chunk_by(|a, b| a.base == b.base) {
            let base = group[0];
            if base.rec != base.base {
                continue;
            }
            let mut streams = Streams::default();
            for r in group {
                streams.data_size += r.streams.data_size;
                streams.data_alloc += r.streams.data_alloc;
                streams.index_alloc += r.streams.index_alloc;
            }
            let names = group.iter().flat_map(|r| d.names_of(r));
            self.layout.record(base.rec, base.attrs, base.modified, streams, names);
        }
        self.layout.finish()
    }
}

/// A run of clusters of a non-resident stream; `lcn` is `None` for a
/// sparse run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    pub vcn: u64,
    pub lcn: Option<u64>,
    pub len: u64,
}

fn le(bytes: &[u8], signed: bool) -> i64 {
    let mut v: u64 = 0;
    for (i, &b) in bytes.iter().enumerate() {
        v |= u64::from(b) << (8 * i);
    }
    let bits = 8 * bytes.len() as u32;
    if signed && bits < 64 && bytes.last().is_some_and(|&b| b & 0x80 != 0) {
        v |= u64::MAX << bits;
    }
    v as i64
}

/// Decodes a run list starting at `vcn`: each run is a header byte (low
/// nibble: length bytes, high nibble: offset bytes, 0 ends), the length,
/// then the signed LCN delta from the previous run (none: sparse).
pub fn runlist(bytes: &[u8], mut vcn: u64) -> Option<Vec<Extent>> {
    let mut out = Vec::new();
    let mut lcn: i64 = 0;
    let mut at = 0;
    loop {
        let head = *bytes.get(at)?;
        if head == 0 {
            return Some(out);
        }
        let (len_bytes, off_bytes) = ((head & 0xF) as usize, (head >> 4) as usize);
        if len_bytes == 0 || len_bytes > 8 || off_bytes > 8 {
            return None;
        }
        let len = le(bytes.get(at + 1..at + 1 + len_bytes)?, false) as u64;
        let start = if off_bytes == 0 {
            None
        } else {
            lcn = lcn.checked_add(le(bytes.get(at + 1 + len_bytes..at + 1 + len_bytes + off_bytes)?, true))?;
            Some(u64::try_from(lcn).ok()?)
        };
        out.push(Extent { vcn, lcn: start, len });
        vcn = vcn.checked_add(len)?;
        at += 1 + len_bytes + off_bytes;
    }
}

/// `$MFT`'s attribute list as record 0 holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttrList {
    Absent,
    Resident(Vec<u8>),
    /// Kept in clusters of its own: their extents and the list's length.
    NonResident { extents: Vec<Extent>, size: u64 },
}

/// From one of `$MFT`'s records (fixed up): the extents of the unnamed
/// `$DATA` pieces it holds, and its attribute list.
pub fn mft_data(record: &[u8]) -> Result<(Vec<Extent>, AttrList), &'static str> {
    let bad = "damaged $MFT record";
    let used = (u32_at(record, 24).ok_or(bad)? as usize).min(record.len());
    let mut at = u16_at(record, 20).ok_or(bad)? as usize;
    let mut extents = Vec::new();
    let mut list = AttrList::Absent;
    while at + 16 <= used {
        let kind = u32_at(record, at).ok_or(bad)?;
        let len = u32_at(record, at + 4).ok_or(bad)? as usize;
        if kind == ATTR_END || len < 16 || at + len > used {
            break;
        }
        let a = &record[at..at + len];
        let non_resident = a[8] != 0;
        if kind == ATTR_DATA && a[9] == 0 && non_resident {
            let lowest = u64_at(a, 16).ok_or(bad)?;
            let runs = u16_at(a, 32).ok_or(bad)? as usize;
            extents.extend(runlist(a.get(runs..).ok_or(bad)?, lowest).ok_or("damaged $MFT run list")?);
        } else if kind == ATTR_ATTRIBUTE_LIST && non_resident {
            let runs = u16_at(a, 32).ok_or(bad)? as usize;
            let list_extents = runlist(a.get(runs..).ok_or(bad)?, 0).ok_or("damaged $MFT attribute list run list")?;
            list = AttrList::NonResident { extents: list_extents, size: u64_at(a, 48).ok_or(bad)? };
        } else if kind == ATTR_ATTRIBUTE_LIST {
            let len = u32_at(a, 16).ok_or(bad)? as usize;
            let off = u16_at(a, 20).ok_or(bad)? as usize;
            list = AttrList::Resident(a.get(off..off + len).ok_or(bad)?.to_vec());
        }
        at += len;
    }
    Ok((extents, list))
}

/// The records an attribute list sends unnamed `$DATA` pieces to, record
/// 0 left out. Entry: type u32 @0, length u16 @4, name length u8 @6,
/// lowest VCN u64 @8, record reference u64 @16.
pub fn list_segments(list: &[u8]) -> Vec<u64> {
    let mut segments = Vec::new();
    let mut e = 0;
    while e + 26 <= list.len() {
        let entry_len = u16_at(list, e + 4).unwrap_or(0) as usize;
        let segment = u64_at(list, e + 16).unwrap_or(0) & MASK48;
        if u32_at(list, e) == Some(ATTR_DATA) && list[e + 6] == 0 && segment != 0 && !segments.contains(&segment) {
            segments.push(segment);
        }
        if entry_len < 26 {
            break;
        }
        e += entry_len;
    }
    segments
}

/// Reads `len` volume bytes from `offset`, both cluster aligned.
pub type ReadDisk<'a> = dyn FnMut(u64, usize) -> Result<Vec<u8>, String> + 'a;

/// MFT or list bytes `range` through `extents`; `None` when part of it is
/// not mapped by them.
fn fetch(read: &mut ReadDisk, extents: &[Extent], cluster: u64, range: Range<u64>) -> Result<Option<Vec<u8>>, String> {
    let mut out = Vec::with_capacity((range.end - range.start) as usize);
    for (disk, len) in pieces(extents, cluster, range) {
        let Some(offset) = disk else { return Ok(None) };
        out.extend(read(offset, len)?);
    }
    Ok(Some(out))
}

/// Record `rec` of `$MFT`, fixed up; `None` when `extents` do not reach it.
fn mft_record(read: &mut ReadDisk, g: &Geometry, extents: &[Extent], rec: u64) -> Result<Option<Vec<u8>>, String> {
    let unit = g.unit();
    let byte = rec * g.record_size;
    let start = byte / unit * unit;
    let Some(raw) = fetch(read, extents, g.cluster, start..start + unit)? else { return Ok(None) };
    let at = (byte - start) as usize;
    let mut record = raw[at..at + g.record_size as usize].to_vec();
    if !fixup(&mut record) {
        return Err(format!("MFT record {rec} is damaged"));
    }
    Ok(Some(record))
}

/// All of `$MFT`'s extents, sorted by VCN: record 0's run list, then the
/// `$DATA` pieces its attribute list (resident or not) sends to extension
/// records. An extension record is read through the extents known so far;
/// one beyond them waits for a later pass, until no pass finds more.
pub fn mft_extents(g: &Geometry, read: &mut ReadDisk) -> Result<Vec<Extent>, String> {
    let start = [Extent { vcn: 0, lcn: Some(g.mft_lcn), len: g.unit() / g.cluster }];
    let record = mft_record(read, g, &start, 0)?.ok_or("$MFT record 0 unreadable")?;
    let (mut extents, list) = mft_data(&record)?;
    extents.sort_unstable_by_key(|e| e.vcn);
    let list = match list {
        AttrList::Absent => Vec::new(),
        AttrList::Resident(bytes) => bytes,
        AttrList::NonResident { extents: list_extents, size } => {
            let len = size.div_ceil(g.cluster) * g.cluster;
            let mut list_extents = list_extents;
            list_extents.sort_unstable_by_key(|e| e.vcn);
            let mut bytes = fetch(read, &list_extents, g.cluster, 0..len)?.ok_or("$MFT attribute list has a hole")?;
            bytes.truncate(size as usize);
            bytes
        }
    };
    let mut pending = list_segments(&list);
    while !pending.is_empty() {
        let before = pending.len();
        let mut left = Vec::new();
        for segment in pending {
            match mft_record(read, g, &extents, segment)? {
                Some(record) => {
                    extents.extend(mft_data(&record)?.0);
                    extents.sort_unstable_by_key(|e| e.vcn);
                }
                None => left.push(segment),
            }
        }
        if left.len() == before {
            return Err(format!("$MFT extension record {} lies outside the known extents", left[0]));
        }
        pending = left;
    }
    if extents.is_empty() {
        return Err("$MFT has no data runs".into());
    }
    extents.sort_unstable_by_key(|e| e.vcn);
    Ok(extents)
}

/// NTFS_VOLUME_DATA_BUFFER, the parts used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    pub sector: u64,
    pub cluster: u64,
    pub record_size: u64,
    /// MftValidDataLength: bytes of `$MFT` ever used.
    pub valid: u64,
    pub mft_lcn: u64,
}

impl Geometry {
    /// BytesPerSector u32 @40, BytesPerCluster @44,
    /// BytesPerFileRecordSegment @48, MftValidDataLength u64 @56,
    /// MftStartLcn @64.
    pub fn parse(b: &[u8]) -> Option<Self> {
        let g = Geometry {
            sector: u64::from(u32_at(b, 40)?),
            cluster: u64::from(u32_at(b, 44)?),
            record_size: u64::from(u32_at(b, 48)?),
            valid: u64_at(b, 56)?,
            mft_lcn: u64_at(b, 64)?,
        };
        let sane = |v: u64| v >= 512 && v.is_power_of_two();
        (sane(g.sector) && sane(g.cluster) && sane(g.record_size)).then_some(g)
    }

    pub fn records(&self) -> u64 {
        self.valid / self.record_size
    }

    /// The smallest read that holds whole clusters and whole records.
    pub fn unit(&self) -> u64 {
        self.cluster.max(self.record_size)
    }
}

/// Where the MFT bytes `range` sit on disk: (volume offset, or `None` for a
/// hole read as zeros, length), in order. `extents` sorted by VCN, as
/// [`mft_extents`] returns them: a fragmented MFT has thousands.
pub fn pieces(extents: &[Extent], cluster: u64, range: Range<u64>) -> Vec<(Option<u64>, usize)> {
    let mut out = Vec::new();
    let mut at = range.start;
    while at < range.end {
        let vcn = at / cluster;
        let next = extents.get(extents.partition_point(|e| e.vcn + e.len <= vcn));
        let (disk, until) = match next {
            Some(e) if e.vcn <= vcn => (e.lcn.map(|lcn| (lcn + vcn - e.vcn) * cluster + at % cluster), (e.vcn + e.len) * cluster),
            Some(e) => (None, e.vcn * cluster),
            None => (None, range.end),
        };
        let end = until.min(range.end);
        match out.last_mut() {
            Some((Some(last), len)) if disk == Some(*last + *len as u64) => *len += (end - at) as usize,
            _ => out.push((disk, (end - at) as usize)),
        }
        at = end;
    }
    out
}

/// One read: records from `first_record` on, `len` bytes, gathered from
/// `pieces`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    pub first_record: u64,
    pub len: usize,
    pub pieces: Vec<(Option<u64>, usize)>,
}

/// Cuts the used part of the MFT into reads of about `chunk` bytes, each a
/// whole number of clusters and records. `Err` when the extents do not
/// map every valid record: a partial MFT must not pass for a whole scan.
pub fn plan(extents: &[Extent], g: &Geometry, chunk: u64) -> Result<Vec<Chunk>, String> {
    let unit = g.unit();
    let mapped = extents.iter().map(|e| (e.vcn + e.len) * g.cluster).max().unwrap_or(0);
    let total = g.valid.div_ceil(unit).saturating_mul(unit).min(mapped / unit * unit);
    let needed = g.valid.div_ceil(g.record_size) * g.record_size;
    if total < needed {
        return Err(format!("$MFT extents map {total} of its {needed} valid bytes"));
    }
    let step = chunk.max(unit).div_ceil(unit) * unit;
    let chunks: Vec<Chunk> = (0..total)
        .step_by(step as usize)
        .map(|start| {
            let end = (start + step).min(total);
            Chunk { first_record: start / g.record_size, len: (end - start) as usize, pieces: pieces(extents, g.cluster, start..end) }
        })
        .collect();
    if let Some(chunk) = chunks.iter().find(|c| c.pieces.iter().any(|p| p.0.is_none())) {
        return Err(format!("$MFT has a hole near record {}", chunk.first_record));
    }
    Ok(chunks)
}

#[cfg(windows)]
pub(crate) use read::scan;

#[cfg(windows)]
mod read {
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc::sync_channel;

    use super::super::volume;
    use super::{mft_extents, plan, Batch, Geometry, Mft};
    use crate::win::{self, Owned};
    use crate::{Progress, ScanError, Tree};

    /// Bytes per read; `FATSHAME_MFT_CHUNK_KIB` overrides it for benchmarks.
    const CHUNK_KIB: usize = 2048;
    /// Unbuffered reads need sector-aligned memory; 4 KiB covers 4Kn disks.
    const ALIGN: usize = 4096;

    fn failed(what: &str, e: u32) -> ScanError {
        ScanError::NtfsUnavailable(format!("{what}: {}", std::io::Error::from_raw_os_error(e as i32)))
    }

    /// A zeroed buffer whose usable part starts on an `ALIGN` boundary.
    struct Aligned {
        raw: Vec<u8>,
        at: usize,
    }

    impl Aligned {
        fn new(len: usize) -> Self {
            let raw = vec![0u8; len + ALIGN];
            let at = raw.as_ptr().align_offset(ALIGN);
            Aligned { raw, at }
        }

        fn get(&mut self, len: usize) -> &mut [u8] {
            &mut self.raw[self.at..self.at + len]
        }
    }

    fn read_at(volume: &Owned, offset: u64, buf: &mut [u8]) -> Result<(), u32> {
        let mut done = 0usize;
        while done < buf.len() {
            let at = offset + done as u64;
            let mut overlapped = win::OVERLAPPED { offset: at as u32, offset_high: (at >> 32) as u32, ..Default::default() };
            let mut got = 0u32;
            let len = (buf.len() - done).min(1 << 30) as u32;
            // SAFETY: a synchronous read into a live buffer of `len` bytes;
            // the OVERLAPPED only carries the offset and outlives the call.
            let ok = unsafe { win::ReadFile(volume.0, buf[done..].as_mut_ptr().cast(), len, &mut got, &mut overlapped) };
            if ok == 0 {
                // SAFETY: reads this thread's last error.
                return Err(unsafe { win::GetLastError() });
            }
            if got == 0 {
                return Err(win::ERROR_HANDLE_EOF);
            }
            done += got as usize;
        }
        Ok(())
    }

    fn read_chunk(volume: &Owned, list: &[(Option<u64>, usize)], buf: &mut [u8]) -> Result<(), u32> {
        let mut at = 0;
        for &(disk, len) in list {
            let piece = &mut buf[at..at + len];
            match disk {
                Some(offset) => read_at(volume, offset, piece)?,
                None => piece.fill(0),
            }
            at += len;
        }
        Ok(())
    }

    pub(crate) fn scan(root: &Path, letter: char, threads: usize, progress: &Progress) -> Result<(Tree, u64), ScanError> {
        volume::local_ntfs(letter)?;
        let first = volume::open(letter, win::FILE_FLAG_NO_BUFFERING)?;
        let mut data = [0u8; 128];
        let got = volume::ioctl(&first, win::FSCTL_GET_NTFS_VOLUME_DATA, &0u64, &mut data).map_err(|e| failed("FSCTL_GET_NTFS_VOLUME_DATA", e))?;
        let g = Geometry::parse(&data[..got]).ok_or_else(|| ScanError::NtfsUnavailable("unexpected NTFS volume data".into()))?;
        progress.total.store(g.records(), Ordering::Relaxed);
        let mut read = |offset: u64, len: usize| -> Result<Vec<u8>, String> {
            let mut buf = Aligned::new(len);
            let raw = buf.get(len);
            read_at(&first, offset, raw).map_err(|e| format!("reading $MFT: {}", std::io::Error::from_raw_os_error(e as i32)))?;
            Ok(raw.to_vec())
        };
        let extents = mft_extents(&g, &mut read).map_err(ScanError::NtfsUnavailable)?;
        let kib = std::env::var("FATSHAME_MFT_CHUNK_KIB").ok().and_then(|v| v.parse::<usize>().ok()).filter(|&k| (64..=65536).contains(&k));
        let chunks = plan(&extents, &g, (kib.unwrap_or(CHUNK_KIB) << 10) as u64).map_err(ScanError::NtfsUnavailable)?;
        let longest = chunks.iter().map(|c| c.len).max().unwrap_or(0);
        let threads = threads.clamp(1, chunks.len().max(1));
        let mut volumes = vec![first];
        for _ in 1..threads {
            volumes.push(volume::open(letter, win::FILE_FLAG_NO_BUFFERING)?);
        }
        let mut mft = Mft::new(root, g.records() as usize);
        let (next, stop) = (AtomicUsize::new(0), AtomicBool::new(false));
        let (tx, rx) = sync_channel::<Batch>(threads);
        let result = std::thread::scope(|s| {
            let readers: Vec<_> = volumes
                .iter()
                .map(|volume| {
                    let (tx, next, stop, chunks) = (tx.clone(), &next, &stop, &chunks);
                    s.spawn(move || -> Result<(), ScanError> {
                        let mut buf = Aligned::new(longest);
                        while !stop.load(Ordering::Relaxed) {
                            let Some(chunk) = chunks.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                            let raw = buf.get(chunk.len);
                            read_chunk(volume, &chunk.pieces, raw).map_err(|e| failed("reading $MFT", e))?;
                            let mut batch = Batch::default();
                            batch.parse(chunk.first_record, raw, g.record_size as usize);
                            if tx.send(batch).is_err() {
                                break;
                            }
                        }
                        Ok(())
                    })
                })
                .collect();
            drop(tx);
            let mut parsed = Ok(());
            for batch in rx.iter() {
                if progress.cancelled() {
                    parsed = Err(ScanError::Cancelled);
                    break;
                }
                let l = &mft.layout;
                let before = (l.files, l.folders, l.bytes);
                mft.add(&batch);
                let l = &mft.layout;
                progress.files.fetch_add(l.files - before.0, Ordering::Relaxed);
                progress.dirs.fetch_add(l.folders - before.1, Ordering::Relaxed);
                progress.bytes.fetch_add(l.bytes - before.2, Ordering::Relaxed);
                progress.done.fetch_add(batch.seen, Ordering::Relaxed);
            }
            if parsed.is_err() {
                stop.store(true, Ordering::Relaxed);
                drop(rx);
            }
            let mut read = Ok(());
            for reader in readers {
                let r = reader.join().expect("MFT reader panicked");
                if read.is_ok() {
                    read = r;
                }
            }
            if read.is_err() {
                stop.store(true, Ordering::Relaxed);
            }
            parsed.and(read)
        });
        result?;
        mft.check_read(g.records()).map_err(ScanError::NtfsUnavailable)?;
        Ok((mft.finish(), 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{flags, NodeId};

    const RECORD: usize = 1024;

    fn put<const N: usize>(b: &mut [u8], at: usize, v: [u8; N]) {
        b[at..at + N].copy_from_slice(&v);
    }

    fn pad8(v: &mut Vec<u8>) {
        while !v.len().is_multiple_of(8) {
            v.push(0);
        }
    }

    fn utf16(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    fn resident(kind: u32, name: &str, value: &[u8]) -> Vec<u8> {
        let mut a = vec![0u8; 24];
        a.extend(utf16(name));
        pad8(&mut a);
        let value_at = a.len();
        a.extend_from_slice(value);
        pad8(&mut a);
        let len = a.len() as u32;
        put(&mut a, 0, kind.to_le_bytes());
        put(&mut a, 4, len.to_le_bytes());
        a[9] = name.encode_utf16().count() as u8;
        put(&mut a, 10, 24u16.to_le_bytes());
        put(&mut a, 16, (value.len() as u32).to_le_bytes());
        put(&mut a, 20, (value_at as u16).to_le_bytes());
        a
    }

    /// Non-resident: (lowest VCN, allocated, size, total allocated when
    /// compressed or sparse) and the run list.
    #[allow(clippy::too_many_arguments)]
    fn non_resident(kind: u32, name: &str, flags: u16, lowest: u64, alloc: u64, size: u64, total: Option<u64>, runs: &[u8]) -> Vec<u8> {
        let header = if total.is_some() { 72 } else { 64 };
        let mut a = vec![0u8; header];
        a.extend(utf16(name));
        pad8(&mut a);
        let runs_at = a.len();
        a.extend_from_slice(runs);
        a.push(0);
        pad8(&mut a);
        let len = a.len() as u32;
        put(&mut a, 0, kind.to_le_bytes());
        put(&mut a, 4, len.to_le_bytes());
        a[8] = 1;
        a[9] = name.encode_utf16().count() as u8;
        put(&mut a, 10, (header as u16).to_le_bytes());
        put(&mut a, 12, flags.to_le_bytes());
        put(&mut a, 16, lowest.to_le_bytes());
        put(&mut a, 32, (runs_at as u16).to_le_bytes());
        put(&mut a, 40, alloc.to_le_bytes());
        put(&mut a, 48, size.to_le_bytes());
        put(&mut a, 56, size.to_le_bytes());
        if let Some(t) = total {
            put(&mut a, 64, t.to_le_bytes());
        }
        a
    }

    /// 2024-01-01 as a FILETIME.
    const JAN_2024: u64 = (1_704_067_200 + 11_644_473_600) * 10_000_000;

    fn si(attrs: u32) -> Vec<u8> {
        let mut v = vec![0u8; 72];
        put(&mut v, 8, JAN_2024.to_le_bytes());
        put(&mut v, 32, attrs.to_le_bytes());
        resident(ATTR_STANDARD_INFORMATION, "", &v)
    }

    fn file_name(parent: u64, name: &str, namespace: u8) -> Vec<u8> {
        let mut v = vec![0u8; 66];
        put(&mut v, 0, (parent | 3 << 48).to_le_bytes());
        v[64] = name.encode_utf16().count() as u8;
        v[65] = namespace;
        v.extend(utf16(name));
        resident(ATTR_FILE_NAME, "", &v)
    }

    /// A FILE record as it sits on disk: update sequence applied.
    fn record(flags: u16, base: u64, attrs: &[Vec<u8>]) -> Vec<u8> {
        let mut r = vec![0u8; RECORD];
        r[..4].copy_from_slice(b"FILE");
        put(&mut r, 4, 48u16.to_le_bytes());
        put(&mut r, 6, ((RECORD / 512 + 1) as u16).to_le_bytes());
        put(&mut r, 20, 56u16.to_le_bytes());
        put(&mut r, 22, flags.to_le_bytes());
        put(&mut r, 32, base.to_le_bytes());
        let mut at = 56;
        for a in attrs {
            r[at..at + a.len()].copy_from_slice(a);
            at += a.len();
        }
        put(&mut r, at, ATTR_END.to_le_bytes());
        put(&mut r, 24, (at as u32 + 8).to_le_bytes());
        put(&mut r, 28, (RECORD as u32).to_le_bytes());
        protect(&mut r);
        r
    }

    fn protect(r: &mut [u8]) {
        let usn = [0x2a, 0x00];
        r[48..50].copy_from_slice(&usn);
        for i in 1..=r.len() / 512 {
            let end = i * 512;
            let (saved, rest) = (r[end - 2], r[end - 1]);
            r[48 + 2 * i] = saved;
            r[49 + 2 * i] = rest;
            r[end - 2..end].copy_from_slice(&usn);
        }
    }

    #[test]
    fn fixups_restore_stride_ends_and_reject_torn_records() {
        // A name long enough to cross the first 512-byte boundary.
        let long = "x".repeat(240);
        let mut r = record(1, 0, &[file_name(5, &long, 1)]);
        assert_eq!(&r[510..512], &[0x2a, 0]);
        let mut torn = r.clone();
        assert!(fixup(&mut r));
        assert_eq!(&r[510..512], &utf16("x")[..]);
        torn[1022] ^= 0xff;
        assert!(!fixup(&mut torn));
        let mut bad = record(1, 0, &[]);
        bad[..4].copy_from_slice(b"BAAD");
        assert!(!fixup(&mut bad));
    }

    fn find(t: &Tree, parent: NodeId, name: &str) -> NodeId {
        *t.children(parent).iter().find(|&&k| t.name(k) == name).unwrap_or_else(|| panic!("{name} missing"))
    }

    #[test]
    fn records_build_the_tree_with_links_streams_and_extensions() {
        const HIDDEN: u32 = 0x2;
        let runs = [0x11, 0x01, 0x10];
        let mut root = record(3, 0, &[si(0), non_resident(ATTR_INDEX_ALLOCATION, "$I30", 0, 0, 4096, 4096, None, &runs)]);
        let records = [
            // 16: free.
            record(0, 0, &[file_name(5, "gone.txt", 1)]),
            // 17: a folder, with its DOS alias.
            record(3, 0, &[si(0), file_name(5, "Documents", 1), file_name(5, "DOCUME~1", 2), non_resident(ATTR_INDEX_ALLOCATION, "$I30", 0, 0, 8192, 8192, None, &runs)]),
            // 18: a hidden file, non-resident data and a resident named stream.
            record(1, 0, &[si(HIDDEN), file_name(17, "report.docx", 1), non_resident(ATTR_DATA, "", 0, 0, 12288, 10_000, None, &runs), resident(ATTR_DATA, "Zone.Identifier", &[b'z'; 26])]),
            // 19: two hard links, resident data.
            record(1, 0, &[si(0), file_name(17, "a.txt", 1), file_name(5, "b.txt", 0), resident(ATTR_DATA, "", b"1234567")]),
            // 20: sparse: 1 GiB long, 64 KiB on disk.
            record(1, 0, &[si(0), file_name(5, "sparse.img", 3), non_resident(ATTR_DATA, "", ATTR_SPARSE, 0, 1 << 30, 1 << 30, Some(65536), &runs)]),
            // 21: WOF: the unnamed stream has the length, the named one the clusters.
            record(1, 0, &[si(0), file_name(5, "wof.exe", 3), non_resident(ATTR_DATA, "", ATTR_SPARSE, 0, 0, 50_000, Some(0), &runs), non_resident(ATTR_DATA, "WofCompressedData", 0, 0, 20_480, 20_000, None, &runs)]),
            // 22: damaged.
            {
                let mut r = record(1, 0, &[si(0), file_name(5, "baad", 1)]);
                r[..4].copy_from_slice(b"BAAD");
                r
            },
            // 23: base of a file kept in pieces.
            record(1, 0, &[si(0), resident(ATTR_ATTRIBUTE_LIST, "", &[0u8; 32]), file_name(5, "big.vhdx", 1)]),
            // 24: its extension: the first data piece and a second name.
            record(1, 23, &[file_name(17, "link.vhdx", 1), non_resident(ATTR_DATA, "", 0, 0, 3 << 30, 3 << 30, None, &runs)]),
            // 25: a later data piece: no sizes count.
            record(1, 23, &[non_resident(ATTR_DATA, "", 0, 100, 999, 999, None, &runs)]),
            // 26: an extension of a base that is not in use.
            record(1, 40, &[file_name(5, "stale", 1), resident(ATTR_DATA, "", b"stale")]),
        ];
        let mut chunk: Vec<u8> = records.concat();
        let mut first = Batch::default();
        first.parse(16, &mut chunk[..7 * RECORD], RECORD);
        let mut second = Batch::default();
        second.parse(23, &mut chunk[7 * RECORD..], RECORD);
        let mut head = Batch::default();
        head.parse(5, &mut root, RECORD);
        assert_eq!((first.records.len(), first.invalid), (5, 1));
        assert_eq!(second.records.len(), 4);

        let mut mft = Mft::new(Path::new("C:\\"), 64);
        // Extensions before their base, children before folders.
        mft.add(&second);
        mft.add(&first);
        mft.add(&head);
        let mut t = mft.finish();
        t.finish();

        assert_eq!(t.node(0).modified, 1_704_067_200);
        let docs = find(&t, 0, "Documents");
        assert!(t.node(docs).is_dir());
        assert!(t.children(0).iter().all(|&k| t.name(k) != "DOCUME~1"));
        let report = find(&t, docs, "report.docx");
        let n = t.node(report);
        assert_eq!((n.size, n.alloc), (10_026, 12_288));
        assert_ne!(n.flags & flags::HIDDEN, 0);
        let (a, b) = (find(&t, docs, "a.txt"), find(&t, 0, "b.txt"));
        assert_eq!((t.node(a).size, t.node(a).flags & flags::LINK), (7, 0));
        assert_eq!((t.node(b).size, t.node(b).flags & flags::LINK), (0, flags::LINK));
        let sparse = t.node(find(&t, 0, "sparse.img"));
        assert_eq!((sparse.size, sparse.alloc), (1 << 30, 65536));
        let wof = t.node(find(&t, 0, "wof.exe"));
        assert_eq!((wof.size, wof.alloc), (50_000, 20_480));
        let big = t.node(find(&t, 0, "big.vhdx"));
        assert_eq!((big.size, big.alloc), (3 << 30, 3 << 30));
        let link = t.node(find(&t, docs, "link.vhdx"));
        assert_eq!((link.size, link.flags & flags::LINK), (0, flags::LINK));
        assert!(t.children(0).iter().all(|&k| t.name(k) != "stale" && t.name(k) != "gone.txt" && t.name(k) != "baad"));
        // Folder: its index plus what is under it.
        assert_eq!(t.node(docs).alloc, 8192 + 12_288);
        assert_eq!(t.node(0).alloc, 4096 + t.children(0).iter().map(|&k| t.node(k).alloc).sum::<u64>());
    }

    #[test]
    fn bad_clusters_count_only_their_backed_runs() {
        // `$BadClus:$Bad` is as long as the volume, all of it one sparse run,
        // with no sparse flag: its allocated size field is the volume size.
        let mut root = record(3, 0, &[si(0)]);
        let mut bad = record(1, 0, &[si(0), file_name(5, "$BadClus", 3), resident(ATTR_DATA, "", b""), non_resident(ATTR_DATA, "$Bad", 0, 0, 255 * 4096, 255 * 4096, None, &[0x01, 0xFF])]);
        let (mut head, mut batch) = (Batch::default(), Batch::default());
        head.parse(5, &mut root, RECORD);
        batch.parse(8, &mut bad, RECORD);
        let mut mft = Mft::new(Path::new("C:\\"), 16);
        mft.add(&head);
        mft.add(&batch);
        let mut t = mft.finish();
        t.finish();
        let meta = find(&t, 0, super::super::layout::METADATA_NAME);
        let n = t.node(find(&t, meta, "$BadClus"));
        assert_eq!((n.size, n.alloc), (0, 0));
    }

    #[test]
    fn runlists_decode_relative_and_sparse_runs() {
        // 16 at 0x1000, 8 at 16 before, 4 sparse, 2 at 16 after.
        let runs = [0x21, 0x10, 0x00, 0x10, 0x11, 0x08, 0xF0, 0x01, 0x04, 0x11, 0x02, 0x10, 0x00];
        assert_eq!(
            runlist(&runs, 0),
            Some(vec![
                Extent { vcn: 0, lcn: Some(4096), len: 16 },
                Extent { vcn: 16, lcn: Some(4080), len: 8 },
                Extent { vcn: 24, lcn: None, len: 4 },
                Extent { vcn: 28, lcn: Some(4096), len: 2 },
            ])
        );
        assert_eq!(runlist(&[0x21, 0x10], 0), None);
    }

    #[test]
    fn the_mft_is_found_and_cut_into_reads() {
        let mut list = vec![0u8; 32];
        put(&mut list, 0, ATTR_DATA.to_le_bytes());
        put(&mut list, 4, 32u16.to_le_bytes());
        put(&mut list, 8, 8u64.to_le_bytes());
        put(&mut list, 16, (3u64 | 1 << 48).to_le_bytes());
        let mut r0 = record(1, 0, &[si(0), resident(ATTR_ATTRIBUTE_LIST, "", &list), file_name(5, "$MFT", 3), non_resident(ATTR_DATA, "", 0, 0, 1 << 20, 1 << 20, None, &[0x21, 0x08, 0x64, 0x00])]);
        assert!(fixup(&mut r0));
        let (extents, list) = mft_data(&r0).unwrap();
        assert_eq!(extents, vec![Extent { vcn: 0, lcn: Some(100), len: 8 }]);
        let AttrList::Resident(list) = list else { panic!("resident list expected") };
        assert_eq!(list_segments(&list), vec![3]);

        let mut volume = vec![0u8; 96];
        put(&mut volume, 40, 512u32.to_le_bytes());
        put(&mut volume, 44, 4096u32.to_le_bytes());
        put(&mut volume, 48, 1024u32.to_le_bytes());
        put(&mut volume, 56, (50 * 1024u64).to_le_bytes());
        put(&mut volume, 64, 100u64.to_le_bytes());
        let g = Geometry::parse(&volume).unwrap();
        assert_eq!((g.records(), g.mft_lcn), (50, 100));
        let extents = [Extent { vcn: 0, lcn: Some(100), len: 8 }, Extent { vcn: 8, lcn: Some(200), len: 8 }];
        let chunks = plan(&extents, &g, 16384).unwrap();
        let at = |lcn: u64| Some(lcn * 4096);
        assert_eq!(chunks.iter().map(|c| (c.first_record, c.len)).collect::<Vec<_>>(), vec![(0, 16384), (16, 16384), (32, 16384), (48, 4096)]);
        assert_eq!(chunks[1].pieces, vec![(at(104), 16384)]);
        assert_eq!(chunks[3].pieces, vec![(at(204), 4096)]);
        // A read across two extents gathers both.
        let chunks = plan(&extents, &g, 12288).unwrap();
        assert_eq!(chunks[2].pieces, vec![(at(106), 8192), (at(200), 4096)]);
        // A hole reads as zeros.
        assert_eq!(pieces(&[Extent { vcn: 2, lcn: Some(9), len: 1 }], 4096, 0..12288), vec![(None, 8192), (at(9), 4096)]);
        assert_eq!(Geometry::parse(&[0u8; 96]), None);
    }

    fn list_entry(kind: u32, lowest: u64, segment: u64) -> Vec<u8> {
        let mut e = vec![0u8; 32];
        put(&mut e, 0, kind.to_le_bytes());
        put(&mut e, 4, 32u16.to_le_bytes());
        put(&mut e, 8, lowest.to_le_bytes());
        put(&mut e, 16, (segment | 1 << 48).to_le_bytes());
        e
    }

    /// A 64-cluster volume with `$MFT` in three extents: 4 clusters at LCN
    /// 10 (record 0, record 3), 4 at 40 (record 20), 2 at 50. Record 0 knows
    /// only the first; its attribute list sits in cluster 30 and lists
    /// record 20 before record 3, so 20 can only be read once 3 is.
    fn fragmented_volume(segments: &[u64]) -> (Geometry, Vec<u8>) {
        const CLUSTER: usize = 4096;
        let g = Geometry { sector: 512, cluster: CLUSTER as u64, record_size: RECORD as u64, valid: 40 * RECORD as u64, mft_lcn: 10 };
        let mut disk = vec![0u8; 64 * CLUSTER];
        let mut list: Vec<u8> = [list_entry(ATTR_STANDARD_INFORMATION, 0, 0), list_entry(ATTR_DATA, 0, 0)].concat();
        for &s in segments {
            list.extend(list_entry(ATTR_DATA, 0, s));
        }
        list.extend(list_entry(ATTR_FILE_NAME, 0, 0));
        let size = list.len() as u64;
        let r0 = record(
            1,
            0,
            &[
                si(0),
                non_resident(ATTR_ATTRIBUTE_LIST, "", 0, 0, CLUSTER as u64, size, None, &[0x11, 0x01, 30]),
                non_resident(ATTR_DATA, "", 0, 0, 10 * CLUSTER as u64, 40 * RECORD as u64, None, &[0x11, 0x04, 10]),
            ],
        );
        let r3 = record(1, 0, &[non_resident(ATTR_DATA, "", 0, 4, 0, 0, None, &[0x11, 0x04, 40])]);
        let r20 = record(1, 0, &[non_resident(ATTR_DATA, "", 0, 8, 0, 0, None, &[0x11, 0x02, 50])]);
        let mut place = |at: usize, bytes: &[u8]| disk[at..at + bytes.len()].copy_from_slice(bytes);
        place(10 * CLUSTER, &r0);
        place(10 * CLUSTER + 3 * RECORD, &r3);
        // Record 20: MFT byte 20 KiB, VCN 5, the second cluster of LCN 40.
        place(41 * CLUSTER, &r20);
        place(30 * CLUSTER, &list);
        (g, disk)
    }

    #[test]
    fn a_non_resident_mft_attribute_list_is_followed() {
        let (g, disk) = fragmented_volume(&[20, 3]);
        let mut reads = Vec::new();
        let mut read = |offset: u64, len: usize| -> Result<Vec<u8>, String> {
            assert!(offset.is_multiple_of(g.cluster) && (len as u64).is_multiple_of(g.cluster), "unaligned read {offset} {len}");
            reads.push(offset / g.cluster);
            Ok(disk[offset as usize..offset as usize + len].to_vec())
        };
        let extents = mft_extents(&g, &mut read).unwrap();
        assert_eq!(
            extents,
            vec![
                Extent { vcn: 0, lcn: Some(10), len: 4 },
                Extent { vcn: 4, lcn: Some(40), len: 4 },
                Extent { vcn: 8, lcn: Some(50), len: 2 },
            ]
        );
        // Record 0, the list cluster, record 3, then record 20 on the
        // second pass, once record 3 has mapped its cluster: the first
        // pass finds it unmapped and reads nothing.
        assert_eq!(reads, vec![10, 30, 10, 41]);
        let chunks = plan(&extents, &g, 1 << 20).unwrap();
        assert_eq!(chunks[0].pieces, vec![(Some(10 * 4096), 16384), (Some(40 * 4096), 16384), (Some(50 * 4096), 8192)]);

        // An extension record no extent reaches is an error, not a loop.
        let (g, disk) = fragmented_volume(&[3, 200]);
        let mut read = |offset: u64, len: usize| Ok(disk[offset as usize..offset as usize + len].to_vec());
        let e = mft_extents(&g, &mut read).unwrap_err();
        assert!(e.contains("record 200"), "{e}");
    }

    #[test]
    fn an_mft_mapped_short_of_its_valid_length_is_an_error() {
        // 8192 valid bytes announced, one 4096-byte cluster mapped.
        let g = Geometry { sector: 512, cluster: 4096, record_size: 1024, valid: 8192, mft_lcn: 10 };
        let e = plan(&[Extent { vcn: 0, lcn: Some(10), len: 1 }], &g, 1 << 20).unwrap_err();
        assert!(e.contains("4096 of its 8192"), "{e}");
        // A hole inside the valid range is as short.
        let holed = [Extent { vcn: 0, lcn: Some(10), len: 1 }, Extent { vcn: 1, lcn: None, len: 1 }];
        assert!(plan(&holed, &g, 1 << 20).unwrap_err().contains("hole"));
        let whole = [Extent { vcn: 0, lcn: Some(10), len: 2 }];
        assert_eq!(plan(&whole, &g, 1 << 20).unwrap().iter().map(|c| c.len).sum::<usize>(), 8192);
        // Every planned record must come back from the readers.
        let mut mft = Mft::new(Path::new("C:\\"), 8);
        let mut chunk = vec![0u8; 4096];
        let mut batch = Batch::default();
        batch.parse(0, &mut chunk, 1024);
        mft.add(&batch);
        assert!(mft.check_read(g.records()).unwrap_err().contains("4 of 8"));
        mft.add(&batch);
        assert_eq!(mft.check_read(g.records()), Ok(()));
    }

    #[test]
    fn a_damaged_in_use_record_fails_the_read_and_free_slots_do_not() {
        let fine = record(1, 0, &[si(0), file_name(5, "a.txt", 1)]);
        let mut torn_free = record(0, 0, &[si(0)]);
        torn_free[1022] ^= 0xff;
        let mut chunk = [fine.clone(), vec![0u8; RECORD], torn_free.clone(), fine.clone()].concat();
        let mut batch = Batch::default();
        batch.parse(0, &mut chunk, RECORD);
        let mut mft = Mft::new(Path::new("C:\\"), 8);
        mft.add(&batch);
        assert_eq!(mft.check_read(4), Ok(()));

        // In use, FILE, its second sector torn: the fixup fails.
        let mut torn = fine.clone();
        torn[1022] ^= 0xff;
        // In use, fixups fine, an attribute running past the record.
        let mut broken = record(1, 0, &[si(0), file_name(5, "b.txt", 1)]);
        let at = 56 + si(0).len();
        assert_eq!(u32_at(&broken, at), Some(ATTR_FILE_NAME));
        broken[at + 16..at + 20].copy_from_slice(&0xffffu32.to_le_bytes());
        let mut chunk = [fine, torn, broken, torn_free].concat();
        let mut batch = Batch::default();
        batch.parse(4, &mut chunk, RECORD);
        let mut mft = Mft::new(Path::new("C:\\"), 8);
        mft.add(&batch);
        let e = mft.check_read(4).unwrap_err();
        assert!(e.contains("2 in-use") && e.contains("record 5"), "{e}");
    }

    #[test]
    fn an_attribute_overrunning_its_record_rejects_the_whole_record() {
        let mut r = record(1, 0, &[si(0), file_name(5, "a.txt", 1)]);
        let at = 56 + si(0).len();
        assert_eq!(u32_at(&r, at), Some(ATTR_FILE_NAME));
        // A name attribute that claims to run past the used bytes.
        r[at + 4..at + 8].copy_from_slice(&0x2000u32.to_le_bytes());
        let mut too_short = record(1, 0, &[si(0), file_name(5, "b.txt", 1)]);
        too_short[at + 4..at + 8].copy_from_slice(&8u32.to_le_bytes());
        let mut chunk = [r, too_short].concat();
        let mut batch = Batch::default();
        batch.parse(9, &mut chunk, RECORD);
        assert!(batch.records.is_empty(), "{:?}", batch.records);
        assert!(batch.names.is_empty() && batch.text.is_empty());
        assert_eq!(batch.damaged, vec![9, 10]);
        let mut mft = Mft::new(Path::new("C:\\\\"), 2);
        mft.add(&batch);
        assert!(mft.check_read(2).unwrap_err().contains("2 in-use"));
    }
}

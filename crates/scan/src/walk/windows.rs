//! Windows listing: one handle per folder read in 64 KiB batches with
//! `GetFileInformationByHandleEx(FileIdExtdDirectoryInfo)`: size,
//! allocation, attributes, times and the file id come with the listing, no
//! call per file. The ids let the walk count a hard-linked file once.
//! Where that class is refused (FAT, some shares), `FindFirstFileExW` with
//! `FindExInfoBasic` and `FIND_FIRST_EX_LARGE_FETCH`, allocation then being
//! the size rounded up to the cluster.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{list_end, Job, ListEnd, Local, ROOT};
use crate::ntfs::layout::{
    filetime_to_unix, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM,
};
use crate::win;
use crate::{flags, Entry, ScanError};

/// UTF-16 path without the final NUL, `\\?\` prefixed.
pub type DirPath = Vec<u16>;

pub struct Context {
    cluster: u64,
}

/// `\\?\` lifts the 260-character limit; it needs an absolute path with
/// backslashes only.
fn long_path(root: &Path) -> Result<Vec<u16>, ScanError> {
    let abs = std::path::absolute(root).map_err(|e| ScanError::Io(root.to_path_buf(), e))?;
    let s = abs.to_string_lossy().replace('/', "\\");
    let s = if s.starts_with(r"\\?\") {
        s
    } else if let Some(unc) = s.strip_prefix(r"\\") {
        format!(r"\\?\UNC\{unc}")
    } else {
        format!(r"\\?\{s}")
    };
    Ok(s.encode_utf16().collect())
}

fn cluster_size(path: &[u16]) -> u64 {
    let mut with_nul = path.to_vec();
    with_nul.push(0);
    let mut volume = [0u16; 1024];
    // SAFETY: NUL-terminated input, output buffer of the length given.
    if unsafe { win::GetVolumePathNameW(with_nul.as_ptr(), volume.as_mut_ptr(), volume.len() as u32) } == 0 {
        return 4096;
    }
    let (mut per_cluster, mut per_sector, mut free, mut total) = (0u32, 0u32, 0u32, 0u32);
    // SAFETY: NUL-terminated root, four live locals.
    let ok = unsafe { win::GetDiskFreeSpaceW(volume.as_ptr(), &mut per_cluster, &mut per_sector, &mut free, &mut total) };
    let cluster = u64::from(per_cluster) * u64::from(per_sector);
    if ok == 0 || cluster == 0 { 4096 } else { cluster }
}

pub fn open(root: &Path) -> Result<(Context, Job, Entry), ScanError> {
    let meta = std::fs::metadata(root).map_err(|e| ScanError::Io(root.to_path_buf(), e))?;
    if !meta.is_dir() {
        return Err(ScanError::Io(root.to_path_buf(), std::io::Error::new(std::io::ErrorKind::NotADirectory, "not a folder")));
    }
    let path = long_path(root)?;
    let ctx = Context { cluster: cluster_size(&path) };
    let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as u32);
    Ok((ctx, Job { path, node: ROOT, dev: 0 }, Entry { modified, ..Default::default() }))
}

/// FILE_ID_EXTD_DIR_INFO offsets.
const NEXT: usize = 0;
const WRITE_TIME: usize = 24;
const END_OF_FILE: usize = 40;
const ALLOCATION: usize = 48;
const ATTRIBUTES: usize = 56;
const NAME_LENGTH: usize = 60;
const FILE_ID: usize = 72;
const NAME: usize = 88;

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

/// Stops between batches when `cancel` is set: the result is dropped anyway.
pub fn read_dir(ctx: &Context, job: &Job, local: &mut Local, found: &mut Vec<Job>, cancel: &AtomicBool) {
    let mut path = Vec::with_capacity(job.path.len() + 1);
    path.extend_from_slice(&job.path);
    path.push(0);
    // SAFETY: NUL-terminated path; the handle is closed by `Owned`.
    let handle = unsafe {
        win::CreateFileW(
            path.as_ptr(),
            win::FILE_LIST_DIRECTORY,
            win::FILE_SHARE_READ | win::FILE_SHARE_WRITE | win::FILE_SHARE_DELETE,
            std::ptr::null(),
            win::OPEN_EXISTING,
            win::FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        )
    };
    if handle == win::INVALID_HANDLE_VALUE {
        local.deny(job.node);
        return;
    }
    let dir = win::Owned(handle);
    if local.scratch.is_empty() {
        local.scratch = vec![0u64; 8192];
    }
    let mut scratch = std::mem::take(&mut local.scratch);
    let mut first = true;
    let mut name: Vec<u16> = Vec::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let len = (scratch.len() * 8) as u32;
        // SAFETY: an 8-aligned buffer of `len` bytes, written by the call.
        let ok = unsafe { win::GetFileInformationByHandleEx(dir.0, win::FILE_ID_EXTD_DIRECTORY_INFO, scratch.as_mut_ptr().cast(), len) };
        if ok == 0 {
            // SAFETY: reads this thread's last error.
            let e = unsafe { win::GetLastError() };
            match list_end(first, e, true) {
                ListEnd::Done => {}
                // The class is not served here: the plain listing.
                ListEnd::FallBack => read_dir_find(ctx, job, local, found, cancel),
                ListEnd::Unread => local.deny(job.node),
            }
            break;
        }
        first = false;
        // SAFETY: the u64 buffer seen as bytes, same length.
        let bytes: &[u8] = unsafe { std::slice::from_raw_parts(scratch.as_ptr().cast(), scratch.len() * 8) };
        let mut at = 0;
        loop {
            let entry = &bytes[at..];
            let name_len = u32_at(entry, NAME_LENGTH) as usize / 2;
            name.clear();
            name.extend(entry[NAME..NAME + name_len * 2].as_chunks::<2>().0.iter().map(|&u| u16::from_le_bytes(u)));
            let id = u64_at(entry, FILE_ID) ^ u64_at(entry, FILE_ID + 8).rotate_left(32);
            add(
                ctx,
                job,
                &name,
                Listed {
                    attrs: u32_at(entry, ATTRIBUTES),
                    write_time: u64_at(entry, WRITE_TIME),
                    size: u64_at(entry, END_OF_FILE),
                    alloc: Some(u64_at(entry, ALLOCATION)),
                    id: Some(id),
                },
                local,
                found,
            );
            let next = u32_at(entry, NEXT) as usize;
            if next == 0 {
                break;
            }
            at += next;
        }
    }
    local.scratch = scratch;
}

fn read_dir_find(ctx: &Context, job: &Job, local: &mut Local, found: &mut Vec<Job>, cancel: &AtomicBool) {
    let mut pattern = Vec::with_capacity(job.path.len() + 3);
    pattern.extend_from_slice(&job.path);
    if pattern.last() != Some(&(b'\\' as u16)) {
        pattern.push(b'\\' as u16);
    }
    pattern.push(b'*' as u16);
    pattern.push(0);
    // SAFETY: plain old data, filled by the call.
    let mut data: win::WIN32_FIND_DATAW = unsafe { std::mem::zeroed() };
    // SAFETY: NUL-terminated pattern, a live output struct.
    let find = unsafe {
        win::FindFirstFileExW(
            pattern.as_ptr(),
            win::FIND_EX_INFO_BASIC,
            &mut data,
            win::FIND_EX_SEARCH_NAME_MATCH,
            std::ptr::null(),
            win::FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    if find == win::INVALID_HANDLE_VALUE {
        // SAFETY: reads this thread's last error.
        let e = unsafe { win::GetLastError() };
        if list_end(true, e, false) != ListEnd::Done {
            local.deny(job.node);
        }
        return;
    }
    loop {
        entry(ctx, job, &data, local, found);
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        // SAFETY: a live find handle and output struct.
        if unsafe { win::FindNextFileW(find, &mut data) } == 0 {
            // SAFETY: reads this thread's last error.
            if list_end(false, unsafe { win::GetLastError() }, false) != ListEnd::Done {
                local.deny(job.node);
            }
            break;
        }
    }
    // SAFETY: closes the handle opened above, once.
    unsafe { win::FindClose(find) };
}

fn entry(ctx: &Context, job: &Job, data: &win::WIN32_FIND_DATAW, local: &mut Local, found: &mut Vec<Job>) {
    let len = data.cFileName.iter().position(|&c| c == 0).unwrap_or(data.cFileName.len());
    let ft = data.ftLastWriteTime;
    let listed = Listed {
        attrs: data.dwFileAttributes,
        write_time: (u64::from(ft.high) << 32) | u64::from(ft.low),
        size: (u64::from(data.nFileSizeHigh) << 32) | u64::from(data.nFileSizeLow),
        alloc: None,
        id: None,
    };
    add(ctx, job, &data.cFileName[..len], listed, local, found);
}

/// One listed entry, whichever call listed it.
struct Listed {
    attrs: u32,
    write_time: u64,
    size: u64,
    /// Clusters on disk when the listing gives them.
    alloc: Option<u64>,
    id: Option<u64>,
}

fn add(ctx: &Context, job: &Job, name: &[u16], listed: Listed, local: &mut Local, found: &mut Vec<Job>) {
    if name == [b'.' as u16] || name == [b'.' as u16, b'.' as u16] {
        return;
    }
    let attrs = listed.attrs;
    let mut entry = Entry { modified: filetime_to_unix(listed.write_time), ..Default::default() };
    if attrs & FILE_ATTRIBUTE_HIDDEN != 0 {
        entry.flags |= flags::HIDDEN;
    }
    if attrs & FILE_ATTRIBUTE_SYSTEM != 0 {
        entry.flags |= flags::SYSTEM;
    }
    let reparse = attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0;
    if reparse {
        entry.flags |= flags::REPARSE;
    }
    if attrs & FILE_ATTRIBUTE_DIRECTORY != 0 {
        entry.flags |= flags::DIR;
        let node = local.push_utf16(job.node, name, entry);
        if !reparse {
            let mut path = Vec::with_capacity(job.path.len() + 1 + name.len());
            path.extend_from_slice(&job.path);
            if path.last() != Some(&(b'\\' as u16)) {
                path.push(b'\\' as u16);
            }
            path.extend_from_slice(name);
            found.push(Job { path, node, dev: 0 });
        }
        return;
    }
    entry.size = listed.size;
    // Cloud placeholders and offline files keep their bytes elsewhere.
    let remote = win::FILE_ATTRIBUTE_OFFLINE | win::FILE_ATTRIBUTE_RECALL_ON_OPEN | win::FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
    entry.alloc = match listed.alloc {
        Some(alloc) => alloc,
        None if attrs & remote != 0 => 0,
        None => entry.size.div_ceil(ctx.cluster) * ctx.cluster,
    };
    let node = local.push_utf16(job.node, name, entry);
    // Only bytes need deduplicating: an empty file's other names add none.
    if let Some(id) = listed.id
        && (entry.size != 0 || entry.alloc != 0)
    {
        local.ids.push((id, node));
    }
}

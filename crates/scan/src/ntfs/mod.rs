//! The NTFS engine: reads the whole volume's file layout with
//! `FSCTL_QUERY_FILE_LAYOUT` (names with parents, stream sizes and
//! allocation, last write times) in one sequential pass over the MFT,
//! without opening a single folder. Windows, admin.

// Without Windows only the tests and the walk's constants use it.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) mod layout;
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) mod mft;

use std::path::Path;

/// The drive letter when `root` names a volume root: `C:\`, `C:`, `\\?\C:\`,
/// `\\.\C:\`. Plain text parsing, so it runs anywhere.
pub(crate) fn volume_root(root: &Path) -> Option<char> {
    let s = root.to_str()?;
    let s = s.strip_prefix(r"\\?\").or_else(|| s.strip_prefix(r"\\.\")).unwrap_or(s);
    let mut chars = s.chars();
    let letter = chars.next()?;
    if !letter.is_ascii_alphabetic() || chars.next()? != ':' {
        return None;
    }
    match chars.as_str() {
        "" | "\\" | "/" => Some(letter.to_ascii_uppercase()),
        _ => None,
    }
}

#[cfg(windows)]
pub(crate) use volume::scan;

#[cfg(windows)]
pub(crate) use mft::scan as scan_mft;

#[cfg(windows)]
mod volume {
    use std::ffi::c_void;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{sync_channel, SyncSender};

    use super::layout::Layout;
    use crate::win::{self, Owned};
    use crate::{Progress, ScanError, Tree};

    /// Output buffer per FSCTL call; `FATSHAME_NTFS_BUFFER_KIB` overrides
    /// it for benchmarks.
    const BUFFER_KIB: usize = 1024;

    const FLAGS: u32 = 0x1 // QUERY_FILE_LAYOUT_RESTART
        | 0x2 // INCLUDE_NAMES
        | 0x4 // INCLUDE_STREAMS
        | 0x10 // INCLUDE_EXTRA_INFO
        | 0x20; // INCLUDE_STREAMS_WITH_NO_CLUSTERS_ALLOCATED: resident and empty `$DATA`

    /// QUERY_FILE_LAYOUT_INPUT with no filter: FilterEntryCount, Flags,
    /// FilterType (NONE), Reserved, then one 16-byte filter slot.
    #[repr(C, align(8))]
    struct Input {
        filter_count: u32,
        flags: u32,
        filter_type: u32,
        reserved: u32,
        filter: [u64; 2],
    }

    pub(super) fn unavailable(what: &str) -> ScanError {
        let e = std::io::Error::last_os_error();
        ScanError::NtfsUnavailable(format!("{what}: {e}"))
    }

    /// Fixed or removable, and formatted NTFS.
    pub(super) fn local_ntfs(letter: char) -> Result<(), ScanError> {
        let root = win::wide(&format!("{letter}:\\"));
        // SAFETY: NUL-terminated input, output buffer of the given length.
        let kind = unsafe { win::GetDriveTypeW(root.as_ptr()) };
        if kind != win::DRIVE_FIXED && kind != win::DRIVE_REMOVABLE {
            return Err(ScanError::NtfsUnavailable(format!("{letter}: is not a local drive")));
        }
        let mut fs = [0u16; 16];
        // SAFETY: as above.
        let ok = unsafe {
            win::GetVolumeInformationW(
                root.as_ptr(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                fs.as_mut_ptr(),
                fs.len() as u32,
            )
        };
        if ok == 0 {
            return Err(unavailable(&format!("{letter}: volume information")));
        }
        let name = String::from_utf16_lossy(&fs);
        let name = name.trim_end_matches('\0');
        if name != "NTFS" {
            return Err(ScanError::NtfsUnavailable(format!("{letter}: is {name}, not NTFS")));
        }
        Ok(())
    }

    /// Bytes written, or the Win32 error. `ERROR_MORE_DATA` with bytes is a
    /// full buffer, not a failure.
    pub(super) fn ioctl<I>(volume: &Owned, code: u32, input: &I, out: &mut [u8]) -> Result<usize, u32> {
        let mut got = 0u32;
        // SAFETY: the input struct and the output buffer outlive the synchronous call.
        let ok = unsafe {
            win::DeviceIoControl(
                volume.0,
                code,
                (input as *const I).cast::<c_void>(),
                size_of::<I>() as u32,
                out.as_mut_ptr().cast(),
                out.len() as u32,
                &mut got,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            // SAFETY: reads this thread's last error.
            let e = unsafe { win::GetLastError() };
            if !(e == win::ERROR_MORE_DATA && got != 0) {
                return Err(e);
            }
        }
        Ok(got as usize)
    }

    /// MFT records in use, from FSCTL_GET_NTFS_VOLUME_DATA: a capacity hint.
    fn records(volume: &Owned) -> usize {
        let mut out = [0u8; 128];
        let Ok(got) = ioctl(volume, win::FSCTL_GET_NTFS_VOLUME_DATA, &0u64, &mut out) else { return 0 };
        if got < 64 {
            return 0;
        }
        let record = u32::from_le_bytes(out[48..52].try_into().unwrap()) as u64;
        let mft = u64::from_le_bytes(out[56..64].try_into().unwrap());
        mft.checked_div(record).map_or(0, |n| n.min(1 << 28) as usize)
    }

    /// `\\.\X:` for reading; `flags`: CreateFileW's flags and attributes.
    pub(super) fn open(letter: char, flags: u32) -> Result<Owned, ScanError> {
        let device = win::wide(&format!(r"\\.\{letter}:"));
        // SAFETY: NUL-terminated path; the handle is owned and closed on drop.
        let handle = unsafe {
            win::CreateFileW(
                device.as_ptr(),
                win::GENERIC_READ,
                win::FILE_SHARE_READ | win::FILE_SHARE_WRITE,
                std::ptr::null(),
                win::OPEN_EXISTING,
                flags,
                std::ptr::null_mut(),
            )
        };
        if handle == win::INVALID_HANDLE_VALUE {
            return Err(unavailable(&format!(r"cannot open \\.\{letter}: (needs administrator)")));
        }
        Ok(Owned(handle))
    }

    /// Reads the layout of records `range` (inclusive; `None`: the whole
    /// volume) and sends each filled buffer to the parser.
    fn read(volume: &Owned, range: Option<(u64, u64)>, buffer_len: usize, out: &SyncSender<Vec<u8>>, stop: &AtomicBool) -> Result<(), ScanError> {
        let mut input = Input { filter_count: 0, flags: FLAGS, filter_type: 0, reserved: 0, filter: [0; 2] };
        if let Some((first, last)) = range {
            input.filter_count = 1;
            input.filter_type = 2; // QUERY_FILE_LAYOUT_FILTER_TYPE_FILEID
            input.filter = [first, last];
        }
        let mut first = true;
        while !stop.load(Ordering::Relaxed) {
            let mut buffer = vec![0u8; buffer_len];
            let got = match ioctl(volume, win::FSCTL_QUERY_FILE_LAYOUT, &input, &mut buffer) {
                Ok(n) => n,
                Err(win::ERROR_HANDLE_EOF | win::ERROR_NO_MORE_FILES) => break,
                Err(e) => {
                    let e = std::io::Error::from_raw_os_error(e as i32);
                    let what = if first { "FSCTL_QUERY_FILE_LAYOUT" } else { "FSCTL_QUERY_FILE_LAYOUT, mid-volume" };
                    return Err(ScanError::NtfsUnavailable(format!("{what}: {e}")));
                }
            };
            first = false;
            input.flags &= !0x1;
            if got < 4 || buffer[..4] == [0; 4] {
                break;
            }
            buffer.truncate(got);
            if out.send(buffer).is_err() {
                break;
            }
        }
        Ok(())
    }

    pub(crate) fn scan(root: &Path, letter: char, threads: usize, progress: &Progress) -> Result<(Tree, u64), ScanError> {
        local_ntfs(letter)?;
        let first = open(letter, 0)?;
        let records = records(&first) as u64;
        let kib = std::env::var("FATSHAME_NTFS_BUFFER_KIB").ok().and_then(|v| v.parse::<usize>().ok()).filter(|&k| (64..=65536).contains(&k));
        let buffer_len = kib.unwrap_or(BUFFER_KIB) << 10;
        // One reader per slice of the MFT, each on its own handle: the
        // kernel serves them in parallel.
        let threads = if records < 4096 { 1 } else { threads.max(1) };
        let mut volumes = vec![first];
        for _ in 1..threads {
            volumes.push(open(letter, 0)?);
        }
        let slice = records.div_ceil(threads as u64).max(1);
        let ranges: Vec<Option<(u64, u64)>> = if threads == 1 {
            vec![None]
        } else {
            (0..threads as u64).map(|i| Some((i * slice, if i + 1 == threads as u64 { u64::from(u32::MAX) } else { (i + 1) * slice - 1 }))).collect()
        };
        let mut layout = Layout::new(root, records as usize);
        let stop = AtomicBool::new(false);
        // One buffer waiting per reader: more only holds memory, the parser
        // keeps up (about 45 ms of parsing for 1 s of reading).
        let (tx, rx) = sync_channel::<Vec<u8>>(threads);
        let result = std::thread::scope(|s| {
            let readers: Vec<_> = volumes
                .iter()
                .zip(&ranges)
                .map(|(volume, &range)| {
                    let (tx, stop) = (tx.clone(), &stop);
                    s.spawn(move || read(volume, range, buffer_len, &tx, stop))
                })
                .collect();
            drop(tx);
            let mut parsed = Ok(());
            for buffer in rx.iter() {
                if progress.cancelled() {
                    parsed = Err(ScanError::Cancelled);
                    break;
                }
                let before = (layout.files, layout.folders, layout.bytes);
                if let Err(e) = layout.feed(&buffer) {
                    parsed = Err(ScanError::NtfsUnavailable(format!("invalid file layout: {}", e.0)));
                    break;
                }
                progress.files.fetch_add(layout.files - before.0, Ordering::Relaxed);
                progress.dirs.fetch_add(layout.folders - before.1, Ordering::Relaxed);
                progress.bytes.fetch_add(layout.bytes - before.2, Ordering::Relaxed);
            }
            if parsed.is_err() {
                stop.store(true, Ordering::Relaxed);
                // Unblocks readers waiting on a full channel.
                drop(rx);
            }
            let mut read = Ok(());
            for reader in readers {
                let r = reader.join().expect("layout reader panicked");
                if read.is_ok() {
                    read = r;
                }
            }
            parsed.and(read)
        });
        result?;
        Ok((layout.finish(), 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_roots() {
        for root in [r"C:\", "c:", r"\\?\D:\", r"\\.\E:\", "C:/"] {
            assert!(volume_root(Path::new(root)).is_some(), "{root}");
        }
        assert_eq!(volume_root(Path::new("c:")), Some('C'));
        for root in [r"C:\Windows", r"\\server\share", "/usr", "", "1:"] {
            assert_eq!(volume_root(Path::new(root)), None, "{root}");
        }
    }
}

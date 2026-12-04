//! Minimal Win32 bindings, declared by hand: the crate has no dependency.

#![allow(non_snake_case, clippy::upper_case_acronyms)]

use std::ffi::c_void;

pub type HANDLE = *mut c_void;
pub type BOOL = i32;

pub const INVALID_HANDLE_VALUE: HANDLE = -1isize as HANDLE;

pub const ERROR_FILE_NOT_FOUND: u32 = 2;
pub const ERROR_NO_MORE_FILES: u32 = 18;
pub const ERROR_HANDLE_EOF: u32 = 38;
pub const ERROR_MORE_DATA: u32 = 234;

pub const GENERIC_READ: u32 = 0x8000_0000;
pub const FILE_SHARE_READ: u32 = 1;
pub const FILE_SHARE_WRITE: u32 = 2;
pub const OPEN_EXISTING: u32 = 3;
pub const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
pub const FILE_SHARE_DELETE: u32 = 4;
pub const FILE_LIST_DIRECTORY: u32 = 1;
pub const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
pub const ERROR_ACCESS_DENIED: u32 = 5;
/// FILE_INFO_BY_HANDLE_CLASS::FileIdExtdDirectoryInfo.
pub const FILE_ID_EXTD_DIRECTORY_INFO: i32 = 19;

pub const DRIVE_REMOVABLE: u32 = 2;
pub const DRIVE_FIXED: u32 = 3;

pub const FIND_EX_INFO_BASIC: i32 = 1;
pub const FIND_EX_SEARCH_NAME_MATCH: i32 = 0;
pub const FIND_FIRST_EX_LARGE_FETCH: u32 = 2;

pub const FILE_ATTRIBUTE_OFFLINE: u32 = 0x1000;
pub const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x4_0000;
pub const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;

/// CTL_CODE(FILE_DEVICE_FILE_SYSTEM, 157, METHOD_NEITHER, FILE_ANY_ACCESS).
pub const FSCTL_QUERY_FILE_LAYOUT: u32 = 0x0009_0277;
/// CTL_CODE(FILE_DEVICE_FILE_SYSTEM, 25, METHOD_BUFFERED, FILE_ANY_ACCESS).
pub const FSCTL_GET_NTFS_VOLUME_DATA: u32 = 0x0009_0064;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FILETIME {
    pub low: u32,
    pub high: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct WIN32_FIND_DATAW {
    pub dwFileAttributes: u32,
    pub ftCreationTime: FILETIME,
    pub ftLastAccessTime: FILETIME,
    pub ftLastWriteTime: FILETIME,
    pub nFileSizeHigh: u32,
    pub nFileSizeLow: u32,
    pub dwReserved0: u32,
    pub dwReserved1: u32,
    pub cFileName: [u16; 260],
    pub cAlternateFileName: [u16; 14],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PROCESS_MEMORY_COUNTERS {
    pub cb: u32,
    pub PageFaultCount: u32,
    pub PeakWorkingSetSize: usize,
    pub WorkingSetSize: usize,
    pub QuotaPeakPagedPoolUsage: usize,
    pub QuotaPagedPoolUsage: usize,
    pub QuotaPeakNonPagedPoolUsage: usize,
    pub QuotaNonPagedPoolUsage: usize,
    pub PagefileUsage: usize,
    pub PeakPagefileUsage: usize,
}

/// OVERLAPPED with the offset arm of its union.
#[repr(C)]
#[derive(Default)]
pub struct OVERLAPPED {
    pub internal: usize,
    pub internal_high: usize,
    pub offset: u32,
    pub offset_high: u32,
    pub event: usize,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn FindFirstFileExW(name: *const u16, level: i32, data: *mut WIN32_FIND_DATAW, search: i32, filter: *const c_void, flags: u32) -> HANDLE;
    pub fn FindNextFileW(find: HANDLE, data: *mut WIN32_FIND_DATAW) -> BOOL;
    pub fn FindClose(find: HANDLE) -> BOOL;
    pub fn GetLastError() -> u32;
    pub fn GetVolumePathNameW(path: *const u16, out: *mut u16, len: u32) -> BOOL;
    pub fn GetDiskFreeSpaceW(root: *const u16, sectors_per_cluster: *mut u32, bytes_per_sector: *mut u32, free: *mut u32, total: *mut u32) -> BOOL;
    pub fn GetDriveTypeW(root: *const u16) -> u32;
    pub fn GetVolumeInformationW(
        root: *const u16,
        name: *mut u16,
        name_len: u32,
        serial: *mut u32,
        max_component: *mut u32,
        fs_flags: *mut u32,
        fs_name: *mut u16,
        fs_name_len: u32,
    ) -> BOOL;
    pub fn CreateFileW(name: *const u16, access: u32, share: u32, security: *const c_void, disposition: u32, flags: u32, template: HANDLE) -> HANDLE;
    pub fn DeviceIoControl(
        device: HANDLE,
        code: u32,
        input: *const c_void,
        input_len: u32,
        output: *mut c_void,
        output_len: u32,
        returned: *mut u32,
        overlapped: *mut c_void,
    ) -> BOOL;
    pub fn CloseHandle(handle: HANDLE) -> BOOL;
    pub fn ReadFile(file: HANDLE, buffer: *mut c_void, len: u32, read: *mut u32, overlapped: *mut OVERLAPPED) -> BOOL;
    pub fn GetFileInformationByHandleEx(file: HANDLE, class: i32, info: *mut c_void, len: u32) -> BOOL;
    pub fn GetCurrentProcess() -> HANDLE;
    pub fn K32GetProcessMemoryInfo(process: HANDLE, counters: *mut PROCESS_MEMORY_COUNTERS, cb: u32) -> BOOL;
}

/// NUL-terminated UTF-16.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// A handle closed on drop.
pub struct Owned(pub HANDLE);

// SAFETY: a kernel handle may be used and closed from any thread.
unsafe impl Send for Owned {}
// SAFETY: as above; DeviceIoControl on a shared handle is thread safe.
unsafe impl Sync for Owned {}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateFileW and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// The peak working set of this process, in bytes.
pub fn peak_working_set() -> u64 {
    let mut counters = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
    // SAFETY: writes the counters into a live local of the size given.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    if ok == 0 { 0 } else { counters.PeakWorkingSetSize as u64 }
}

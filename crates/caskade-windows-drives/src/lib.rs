//! Drive enumeration without opening a potentially offline volume.
#![cfg(windows)]

/// The system bit mask, with A in the least significant bit. Zero on failure.
pub fn logical_drives() -> u32 {
    // SAFETY: GetLogicalDrives takes no pointers and has no preconditions.
    unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() }
}

/// Resolve mount points as well as drive letters.
pub fn same_volume(a: &std::path::Path, b: &std::path::Path) -> bool {
    fn volume(path: &std::path::Path) -> Option<Vec<u16>> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{
            GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
        };
        let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut mount = vec![0u16; 32768];
        let mut guid = vec![0u16; 64];
        // SAFETY: null-terminated input, writable buffers with lengths in
        // UTF-16 code units, and only a successful mount is used as input.
        unsafe {
            if GetVolumePathNameW(path.as_ptr(), mount.as_mut_ptr(), mount.len() as u32) == 0 {
                return None;
            }
            if GetVolumeNameForVolumeMountPointW(
                mount.as_ptr(),
                guid.as_mut_ptr(),
                guid.len() as u32,
            ) == 0
            {
                return None;
            }
        }
        Some(guid)
    }
    match (volume(a), volume(b)) {
        (Some(a), Some(b)) => a == b,
        _ => a.components().next() == b.components().next(),
    }
}

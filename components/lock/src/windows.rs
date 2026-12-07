use crate::{LockState, PrimaryStateLarva};
use anyhow::bail;
use std::mem::transmute;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::Duration;
use std::{io, ptr};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_IO_PENDING, ERROR_LOCK_VIOLATION, ERROR_SUCCESS, FALSE, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE, TRUE, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx, OPEN_ALWAYS, ReadFile, UnlockFileEx, WriteFile};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows_sys::core::BOOL;

pub type PrimaryLarva = PrimaryState;
pub type PrimaryAdult = PrimaryState;

pub struct PrimaryState {
    handle: OwnedHandle,
}

pub struct Secondary {
    handle: OwnedHandle,
}

pub fn new(path: &Path, timeout: Option<Duration>) -> anyhow::Result<LockState> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    unsafe {
        let handle = open_async(path)?;
        let owned = OwnedHandle::from_raw_handle(handle as RawHandle);
        if lock(handle, true, None)? {
            Ok(LockState::Primary(PrimaryStateLarva(PrimaryState { handle: owned })))
        } else {
            if !lock(handle, false, timeout)? {
                match timeout {
                    Some(timeout) => bail!("Cannot acquire Shared Lock in {} ms", timeout.as_millis()),
                    None => bail!("Cannot acquire Shared Lock immediately")
                }
            }

            let port = read_port(handle)?;
            Ok(LockState::Secondary(super::SecondaryState { port, state: Secondary { handle: owned } }))
        }
    }
}

impl PrimaryState {
    pub fn mature(self, port: u16) -> anyhow::Result<PrimaryAdult> {
        unsafe {
            let handle = self.handle.as_raw_handle() as HANDLE;
            write_port(handle, port)?;
            if !lock(handle, false, None)? {
                bail!("Cannot downgrade Exclusive Lock to Shared Lock (which shouldn't fail on Windows!).");
            }
            unlock(handle)?;
        };
        Ok(self)
    }
}

impl Secondary {
    pub fn try_takeover(self, timeout: Option<Duration>) -> anyhow::Result<PrimaryStateLarva> {
        unsafe {
            let handle = self.handle.as_raw_handle() as HANDLE;
            unlock(handle)?;
            if !lock(handle, true, timeout)? {
                match timeout {
                    Some(timeout) => bail!("Cannot acquire Exclusive Lock in {} ms", timeout.as_millis()),
                    None => bail!("Cannot acquire Exclusive Lock immediately")
                }
            }
            Ok(PrimaryStateLarva(PrimaryLarva { handle: self.handle }))
        }
    }
}

unsafe fn open_async(path: &Path) -> io::Result<HANDLE> {
    let handle = unsafe {
        let path: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        CreateFileW(
            path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null_mut(),
            OPEN_ALWAYS,
            FILE_FLAG_OVERLAPPED,
            ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    Ok(handle)
}

unsafe fn lock(handle: HANDLE, exclusive: bool, timeout: Option<Duration>) -> io::Result<bool> {
    let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
    let timeout = timeout
        .map(|timeout| {
            let event = unsafe { CreateEventW(null_mut(), TRUE, FALSE, null()) };
            if event == null_mut() {
                return Err(io::Error::last_os_error());
            }
            overlapped.hEvent = event;
            Ok((
                event,
                u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX),
                scopeguard::guard(event, |h| unsafe { CloseHandle(h); })
            ))
        })
        .transpose()?;

    let mut flags = 0;
    if timeout.is_none() { flags |= LOCKFILE_FAIL_IMMEDIATELY; }
    if exclusive { flags |= LOCKFILE_EXCLUSIVE_LOCK; }

    let result = unsafe { LockFileEx(handle, flags, 0, 1, 0, &mut overlapped) };
    if result != FALSE {
        return Ok(true);
    }

    match unsafe { GetLastError() } {
        ERROR_SUCCESS => Ok(true),
        ERROR_LOCK_VIOLATION => Ok(false),
        ERROR_IO_PENDING if let Some((event, timeout_ms, _)) = timeout => {
            if unsafe { WaitForSingleObject(event, timeout_ms) } == WAIT_OBJECT_0 {
                Ok(true)
            } else {
                unsafe {
                    CancelIoEx(handle, &mut overlapped);
                    WaitForSingleObject(event, INFINITE);
                }
                Ok(false)
            }
        }
        v => Err(io::Error::from_raw_os_error(v as _)),
    }
}

unsafe fn unlock(handle: HANDLE) -> io::Result<()> {
    let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
    if unsafe { UnlockFileEx(handle, 0, 1, 0, &mut overlapped) } == FALSE {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

unsafe fn read_port(handle: HANDLE) -> io::Result<u16> {
    let read: unsafe extern "system" fn(HANDLE, *mut u8, u32, *mut u32, *mut OVERLAPPED) -> BOOL = ReadFile;

    let mut buf = [0u8; 2];
    unsafe { access_port(handle, &mut buf, &read)? };
    Ok(u16::from_le_bytes(buf))
}

#[allow(clippy::missing_transmute_annotations)]
unsafe fn write_port(handle: HANDLE, value: u16) -> io::Result<()> {
    let write: unsafe extern "system" fn(HANDLE, *const u8, u32, *mut u32, *mut OVERLAPPED) -> BOOL = WriteFile;

    let mut buf = value.to_le_bytes();
    unsafe { access_port(handle, &mut buf, transmute(&write), )? };
    Ok(())
}

#[inline]
unsafe fn access_port(
    handle: HANDLE,
    buf: &mut [u8],
    function: &unsafe extern "system" fn (HANDLE, *mut u8, u32, *mut u32, *mut OVERLAPPED) -> BOOL,
) -> io::Result<()> {
    let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
    let event = unsafe { CreateEventW(null_mut(), TRUE, FALSE, null()) };
    if event.is_null() {
        return Err(io::Error::last_os_error());
    }
    overlapped.hEvent = event;
    scopeguard::defer! { unsafe { CloseHandle(event); }}

    let required_count = buf.len() as u32;
    let mut count = 0;
    let result = unsafe { function(handle, buf.as_mut_ptr(), required_count, &mut count, &mut overlapped) };
    if result == FALSE {
        let error = unsafe { GetLastError() };
        if error != ERROR_IO_PENDING {
            return Err(io::Error::from_raw_os_error(error as _));
        } else {
            if unsafe { GetOverlappedResult(handle, &mut overlapped, &mut count, TRUE) } == FALSE {
                return Err(io::Error::last_os_error());
            }
        }
    }
    if count != required_count {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "unexpected EOF on lock file"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lock() {
        let lock = std::env::temp_dir().join(format!(
            "lockfile-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()
        ));

        {
            let LockState::Primary(larva) = LockState::new(&lock, Some(Duration::from_secs(5))).unwrap() else {
                panic!("LockState was not primary");
            };

            {
                LockState::new(&lock, Some(Duration::from_secs(1))).map(|_| ()).unwrap_err();
            }

            let primary = larva.mature(42).unwrap();

            {
                let LockState::Secondary(secondary) = LockState::new(&lock, Some(Duration::from_secs(5))).unwrap() else {
                    panic!("LockState was not secondary");
                };
                assert_eq!(secondary.port(), 42, "Port must be 42");
                {
                    let LockState::Secondary(secondary) = LockState::new(&lock, Some(Duration::from_secs(5))).unwrap() else {
                        panic!("LockState was not secondary");
                    };
                    assert_eq!(secondary.port(), 42, "Port must be 42");
                }
                drop(secondary);
            }

            {
                let LockState::Secondary(secondary) = LockState::new(&lock, Some(Duration::from_secs(5))).unwrap() else {
                    panic!("LockState was not secondary");
                };
                assert_eq!(secondary.port(), 42, "Port must be 42");
            }

            drop(primary)
        }

        {
            let LockState::Primary(_) = LockState::new(&lock, Some(Duration::from_secs(5))).unwrap() else {
                panic!("LockState was not primary");
            };
        }
    }
}
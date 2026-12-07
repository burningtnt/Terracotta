use parking_lot::Mutex;
use std::fs::{File, create_dir_all};
use std::io::{Seek, SeekFrom, Write};
use std::ops::DerefMut;
use std::path::Path;
use std::sync::Arc;
use std::{io, thread};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, FALSE, GetLastError, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::SYNCHRONIZE;
use windows_sys::Win32::System::Console::{AttachConsole, FreeConsole};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32, Process32First, Process32Next, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::Threading::{INFINITE, OpenProcess, WaitForSingleObject};

pub struct Logger {
    file: &'static Mutex<File>,
}

impl Logger {
    pub fn new(file: &Path) -> anyhow::Result<Logger> {
        Self::try_attach_console();

        if let Some(parent) = file.parent() {
            create_dir_all(parent)?
        }

        let file: &'static _ = Box::leak::<'static>(Box::new(Mutex::new(File::create_new(file)?)));
        std::panic::update_hook(|prev, info| {
            let data = Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
            io::set_output_capture(Some(data.clone()));
            prev(info);
            io::set_output_capture(None);

            if let Ok(data) = data.lock() {
                let _ = file.lock().write_all(data.as_ref());
            }
        });
        Ok(Logger { file })
    }

    pub fn log(&self, module: &str, msg: std::fmt::Arguments<'_>) {
        self.log_to(&mut io::stdout(), module, msg);
        self.log_to(&mut *self.file.lock(), module, msg);
    }

    pub fn log_to(&self, writer: &mut dyn Write, module: &str, msg: std::fmt::Arguments<'_>) {
        let mut perform = || {
            writer.write_all("[".as_bytes())?;
            writer.write_all(module.as_bytes())?;
            writer.write_all("]: ".as_bytes())?;
            writer.write_fmt(msg)?;
            writer.write_all("\n".as_bytes())?;
            Ok(())
        };

        if cfg!(debug_assertions) {
            perform().unwrap();
        } else {
            let _: anyhow::Result<()> = perform();
        }
    }

    pub fn acquire_log(&self, consumer: &mut dyn Write) -> anyhow::Result<()> {
        let mut file = self.file.lock();
        let pos = file.stream_position()?;
        file.seek(SeekFrom::Start(0))?;
        let v = io::copy(file.deref_mut(), consumer);
        file.seek(SeekFrom::Start(pos))?;
        v?;
        Ok(())
    }

    fn try_attach_console() {
        unsafe {
            if AttachConsole(u32::MAX) == 0 && GetLastError() != ERROR_ACCESS_DENIED {
                return;
            }

            let parent_id = 'parent_id: {
                let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
                if snapshot == INVALID_HANDLE_VALUE {
                    debug_assert!(false, "Cannot call CreateToolhelp32Snapshot: {:?}", GetLastError());
                    return;
                }

                scopeguard::defer! {
                CloseHandle(snapshot);
            }

                let mut entry: PROCESSENTRY32 = std::mem::zeroed();
                entry.dwSize = size_of::<PROCESSENTRY32>() as u32;
                if Process32First(snapshot, &mut entry) == FALSE {
                    debug_assert!(false, "Cannot call Process32First: {:?}", GetLastError());
                    return;
                }

                let current_pid = std::process::id();
                loop {
                    if entry.th32ProcessID == current_pid {
                        break 'parent_id entry.th32ParentProcessID;
                    }
                    if Process32Next(snapshot, &mut entry) == FALSE {
                        break;
                    }
                }

                return;
            };

            let parent = OpenProcess(SYNCHRONIZE, FALSE, parent_id);
            if parent.is_null() {
                debug_assert!(false, "Cannot call OpenProcess: {:?}", GetLastError());
                return;
            }

            let parent = std::sync::atomic::AtomicPtr::new(parent);
            thread::spawn(move || {
                let parent = parent.load(std::sync::atomic::Ordering::Acquire);
                WaitForSingleObject(parent, INFINITE);
                FreeConsole();
                CloseHandle(parent);
            });
        };
    }
}

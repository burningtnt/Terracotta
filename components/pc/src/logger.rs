use anyhow::bail;
use std::thread;
use tracing::Level;
use tracing_appender::rolling::Rotation;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::Layer;
use tracing_subscriber::fmt::writer::MakeWriterExt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, FALSE, GetLastError, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::SYNCHRONIZE;
use windows_sys::Win32::System::Console::{AttachConsole, FreeConsole};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32, Process32First, Process32Next, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::Threading::{INFINITE, OpenProcess, WaitForSingleObject};

pub fn initialize() -> anyhow::Result<()> {
    std::panic::set_hook(Box::new(|info| {
        let location = info.location();
        tracing::error!(
            target: "panic",
            panic = %info,
            file = location.map(|l| l.file()),
            line = location.map(|l| l.line()),
            column = location.map(|l| l.column()),
            "Panic occurred"
        );
    }));

    #[cfg(target_family = "windows")]
    let _ = try_attach_console()?;

    let filter = EnvFilter::new("info,easytier=off");

    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer()
            .with_ansi(true)
            .with_writer(std::io::stdout
                .with_max_level(Level::INFO)
            )
            // .with_filter(filter.clone())
        )
        .with(tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(tracing_appender::rolling::Builder::new()
                .filename_prefix("terracotta")
                .filename_suffix("log")
                .rotation(Rotation::MINUTELY)
                .latest_symlink("terracotta.log")
                .max_log_files(25)
                .build(std::env::current_dir()?.join("logs"))?
                .with_max_level(Level::INFO)
            )
            .with_filter(filter)
        )
        .init();

    Ok(())
}

#[cfg(target_family = "windows")]
fn try_attach_console() -> anyhow::Result<bool> {
    unsafe {
        if AttachConsole(u32::MAX) == 0 && GetLastError() != ERROR_ACCESS_DENIED {
            return Ok(false);
        }

        let parent_id = 'parent_id: {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                bail!("Cannot call CreateToolhelp32Snapshot: {}", GetLastError());
            }

            scopeguard::defer! { CloseHandle(snapshot); }

            let mut entry: PROCESSENTRY32 = std::mem::zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32>() as u32;
            if Process32First(snapshot, &mut entry) == FALSE {
                bail!("Cannot call Process32First: {}", GetLastError());
            }
            let current_pid = std::process::id();
            loop {
                if entry.th32ProcessID == current_pid {
                    break 'parent_id entry.th32ParentProcessID;
                }
                if Process32Next(snapshot, &mut entry) == FALSE { // Fucking RustRover misconsider these codes as unreachable!
                    bail!("Cannot call Process32Next: {}", GetLastError());
                }
            }
        };

        let parent = OpenProcess(SYNCHRONIZE, FALSE, parent_id);
        if parent.is_null() {
            bail!("Cannot call OpenProcess: {}", GetLastError());
        }

        let parent = std::sync::atomic::AtomicPtr::new(parent);
        thread::spawn(move || {
            let parent = parent.load(std::sync::atomic::Ordering::Acquire);
            WaitForSingleObject(parent, INFINITE);
            FreeConsole();
            CloseHandle(parent);
        });

        Ok(true)
    }
}

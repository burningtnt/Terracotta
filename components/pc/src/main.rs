#![cfg_attr(all(target_os = "windows"), windows_subsystem = "windows")]
#![cfg_attr(
    all(target_os = "windows"),
    feature(panic_update_hook, internal_output_capture)
)]
#![feature(
    panic_backtrace_config,
    const_trait_impl,
    sync_unsafe_cell,
    deref_patterns,
)]
#![allow(incomplete_features)]
#![cfg(any(target_os = "windows", target_os = "linux", target_os = "freebsd"))]

extern crate alloc;
extern crate core;

mod logger;
mod server;

use anyhow::Context;
use lock::{LockState, SecondaryState};
use rocket::serde::json::serde_json;
use rocket::tokio;
use rocket::tokio::runtime::LocalOptions;
use std::fs::File;
use std::path::Path;
use std::{
    env, fs,
    io::Write,
    time::Duration,
};
use crate::server::RuntimeContext;

const MOTD: &str = "§6§l陶瓦联机大厅";

struct ApplicationArgument {
    motd: Option<String>,
    vendor_variant: Option<String>,
    machine_id: Option<String>,
    port_transfer: String,
}

impl ApplicationArgument {
    fn new(port_transfer: String) -> Self {
        ApplicationArgument { motd: None, vendor_variant: None, machine_id: None, port_transfer }
    }

    fn set_port(&self, port: u16) -> anyhow::Result<()> {
        set_port(&self.port_transfer, port)
    }

    fn resolve(self) -> anyhow::Result<ApplicationSetup> {
        Ok(ApplicationSetup {
            motd: self.motd.map(|s| s.leak() as &_).unwrap_or(MOTD),
            vendor: self.vendor_variant
                .map(|variant| format!("Terracotta {}, EasyTier {}, {}", env!("TERRACOTTA_VERSION"), RuntimeContext::ET_VERSION, variant))
                .unwrap_or_else(|| format!("Terracotta {}, EasyTier {}", env!("TERRACOTTA_VERSION"), RuntimeContext::ET_VERSION))
                .leak(),
            machine_id: String::leak(match self.machine_id {
                Some(machine_id) => machine_id,
                None => mid::get("feebc1ea-426b-4b31-bcec-93e168fcaf80")?
            }),
            port_transfer: self.port_transfer.leak()
        })
    }
}

#[derive(Copy, Clone)]
struct ApplicationSetup {
    motd: &'static str,
    vendor: &'static str,
    machine_id: &'static str,
    port_transfer: &'static str,
}

impl ApplicationSetup {
    fn set_port(&self, port: u16) -> anyhow::Result<()> {
        set_port(self.port_transfer, port)
    }
}

fn main() {
    std::panic::set_backtrace_style(cfg_select! {
        debug_assertions => std::panic::BacktraceStyle::Short,
        _ =>  std::panic::BacktraceStyle::Full,
    });

    fn main_panic() {
        println!("Welcoming using Terracotta | 陶瓦联机");
        println!("Usage: terracotta [OPTIONS]");
        println!("Options:");
        println!("  --help:        Print this help message");
        println!("  --hmcl <file>: Run terracotta with the Port Transfer Protocol 'HMCL'");
        #[cfg(debug_assertions)]
        println!("  --dev:         Run terracotta in development environment.");
    }

    let arguments = env::args().skip(1).collect::<Vec<_>>();
    match arguments.len() {
        0 => {
            let _ = native_dialog::DialogBuilder::message()
                .set_level(native_dialog::MessageLevel::Error)
                .set_title("Terracotta | 陶瓦联机")
                .set_text("即将为您打开 HMCL 的下载页面。\n\n\
                           陶瓦联机不再支持以独立模式运行，请使用 HMCL 启动器内置的联机功能。\n\
                           如果您是想要接入陶瓦联机的开发者，请与 Burning_TNT 联系。")
                .alert()
                .show();
            let _ = open::that("https://hmcl.huangyuhui.net/");
        }
        2 => match arguments[0].as_str() {
            "--hmcl" => {
                if let Err(e) = main_general(ApplicationArgument::new(arguments[1].clone())) {
                    let _ = native_dialog::DialogBuilder::message()
                        .set_level(native_dialog::MessageLevel::Error)
                        .set_title("Terracotta | 陶瓦联机")
                        .set_text(format!("陶瓦联机初始化失败，请尝试重启计算机。\n\n 错误信息：{:?}", e))
                        .alert()
                        .show();
                };
            }
            _ => main_panic(),
        },
        _ => main_panic(),
    };
}

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

fn main_general(mode: ApplicationArgument) -> anyhow::Result<()> {
    let base = if cfg!(target_os = "macos") && let Ok(home) = env::var("HOME") {
        Path::new(&home).join("terracotta")
    } else {
        Path::new(&env::temp_dir()).join("terracotta")
    };
    fs::create_dir_all(&base)?;

    let lockfile = LockState::new(&base.join("terracotta.lock2"), TIMEOUT)?;
    match lockfile {
        LockState::Primary(larva) => server::execute(larva, mode),
        LockState::Secondary(secondary) => {
            match try_takeover(secondary)? {
                LockState::Primary(larva) => server::execute(larva, mode),
                LockState::Secondary(secondary) => main_secondary(secondary, mode)?,
            }
        }
    }
}

fn try_takeover(lockfile: SecondaryState) -> anyhow::Result<LockState> {
    Ok(match try_negotiate_with(lockfile.port()) {
        Ok(true) => LockState::Primary(lockfile.try_takeover(TIMEOUT).context("Cannot takeover after 5s")?),
        Ok(false) => LockState::Secondary(lockfile),
        Err(e) => LockState::Primary(lockfile.try_takeover(TIMEOUT).with_context(|| format!("Cannot takeover after 5s, and negotiation failed: {}", e))?),
    })
}

fn try_negotiate_with(port: u16) -> anyhow::Result<bool> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build_local(LocalOptions::default())
        .context("Cannot build a local async runtime")?
        .block_on(async {
            let client = reqwest::Client::new();

            let body = client.get(format!("http://127.0.0.1:{}/meta", port))
                .send().await.context("/meta: connection failed")?
                .text().await.context("/meta: invalid response")?;

            fn compile_timestamp(v: &serde_json::Value) -> Option<u128> {
                v.get("compile_timestamp")?.as_str()?.parse::<u128>().ok()
            }

            let compile_timestamp = compile_timestamp(&serde_json::from_str::<'_, serde_json::Value>(&body)?).context("Cannot access $.compile_timestamp as a string")?;
            if macros::compile_time!() <= compile_timestamp {
                return Ok(false);
            }

            client.get(format!("http://127.0.0.1:{}/panic?peaceful=true", port))
                .send().await
                .err().context("Cannot close the existing instance")?;
            Ok(true)
        })
}

fn main_secondary(lockfile: SecondaryState, mode: ApplicationArgument) -> anyhow::Result<!> {
    let _ = open::that(format!("http://127.0.0.1:{}/", lockfile.port()));
    mode.set_port(lockfile.port())?;
    std::process::exit(0);
}

fn set_port(file: &str, port: u16) -> anyhow::Result<()> {
    let temp = format!("{}.tmp", file);
    let mut f = File::create(&temp)?;
    write!(f, "{{\"port\": {}}}", port)?;
    fs::rename(&temp, file)?;
    Ok(())
}

use crate::logger::Logger;
use crate::server::mc::fakeserver::FakeServer;
use crate::{ApplicationArgument, ApplicationSetup};
use chrono::{Datelike, Timelike};
use core::fmt::Arguments;
use lock::PrimaryStateLarva;
use rocket::tokio::sync::watch::Receiver;
use std::cell::SyncUnsafeCell;
use std::path::PathBuf;
use terracotta::easytier::EasyTier;
use terracotta::easytier::argument::Argument;
use tokio_util::sync::CancellationToken;
use crate::server::mc::scanning::create_mc_server;
use crate::server::mc::servermonitor::create_mc_monitor;

mod mc;
mod http;

static LOGGER: SyncUnsafeCell<Option<&'static RuntimeContext>> = SyncUnsafeCell::new(None);

#[macro_export]
macro_rules! logging {
    ($prefix:expr, $($arg:tt)*) => {
        $crate::server::RuntimeContext::get().logger.log($prefix, std::format_args!($($arg)*));
    };
}

pub struct RuntimeContext {
    setup: ApplicationSetup,
    log_path: PathBuf,
    logger: Logger,
}

impl RuntimeContext {
    pub const ET_VERSION: &str = et_linkage::VERSION;

    pub fn get() -> &'static RuntimeContext {
        unsafe { LOGGER.get().read_volatile() }.expect("Application must initialize logging context!")
    }
}

#[async_trait::async_trait]
impl terracotta::Context for &RuntimeContext {
    fn log(&self, module: &str, msg: Arguments<'_>) {
        self.logger.log(module, msg);
    }

    async fn scan_minecraft_servers(&self) -> Receiver<u16> {
        // TODO: Refactor MinecrafScanner to tokio async style
        let mode = self.setup;
        create_mc_server(Box::new(move |motd| motd != mode.motd))
    }

    async fn monitor_minecraft_server(&self, port: u16) -> Receiver<Option<bool>> {
        create_mc_monitor(port)
    }

    async fn broadcast_lan_world(&self, port: u16) -> CancellationToken {
        // TODO: Refactor FakeServer to tokio async style
        let server = FakeServer::create(port, self.setup.motd);

        let token = CancellationToken::new();
        let watcher = token.clone();
        tokio::spawn(async move {
            watcher.cancelled().await;
            drop(server)
        });
        token
    }

    async fn invoke_easytier(&self, arguments: &[Argument]) -> anyhow::Result<Box<dyn EasyTier>> {
        et_linkage::invoke_easytier(arguments, None).await
    }

    fn acquire_version(&self) -> &str {
        env!("TERRACOTTA_VERSION")
    }

    fn acquire_easytier_version(&self) -> &str {
        RuntimeContext::ET_VERSION
    }
}

pub fn execute(lockfile: PrimaryStateLarva, mode: ApplicationArgument) -> anyhow::Result<()> {
    let mode = mode.resolve()?;

    let now = chrono::Local::now();
    let mut logging = std::env::current_dir()?;
    logging.push("logs");
    logging.push(format!(
        "{:04}-{:02}-{:02}-{:02}-{:02}-{:02}.log",
        now.year(), now.month(), now.day(),
        now.hour(), now.minute(), now.second()
    ));

    let runtime: &_ = Box::leak(Box::new(RuntimeContext { setup: mode, logger: Logger::new(&logging)?, log_path: logging }));
    unsafe { LOGGER.get().write_volatile(Some(runtime)) };
    terracotta::init_context(runtime);

    http::server_main(lockfile, mode)
}

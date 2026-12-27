use crate::server::mc::fakeserver::FakeServer;
use crate::server::mc::scanning;
use crate::server::mc::servermonitor;
use crate::{ApplicationArgument, ApplicationSetup, logger};
use core::fmt::Arguments;
use lock::PrimaryStateLarva;
use std::cell::SyncUnsafeCell;
use terracotta::easytier::EasyTier;
use terracotta::easytier::argument::Argument;
use tokio::sync::{oneshot, watch};
use tokio_util::sync::CancellationToken;

mod mc;
mod http;

static LOGGER: SyncUnsafeCell<Option<&'static RuntimeContext>> = SyncUnsafeCell::new(None);

#[macro_export]
macro_rules! logging {
    ($module:expr, $($arg:tt)*) => {
        ::tracing::info!(target = $module, "{}", std::format_args!($($arg)*));
    };
}

pub struct RuntimeContext {
    setup: ApplicationSetup,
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
        tracing::info!(module = module, "{}", msg);
    }

    async fn scan_minecraft_servers(&self) -> oneshot::Receiver<u16> {
        let mode = self.setup;
        scanning::new(move |motd| motd != mode.motd)
    }

    async fn monitor_minecraft_server(&self, port: u16) -> watch::Receiver<Option<bool>> {
        servermonitor::new(port)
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
    logger::initialize()?;

    let mode = mode.resolve()?;
    let runtime: &_ = Box::leak(Box::new(RuntimeContext { setup: mode }));
    unsafe { LOGGER.get().write_volatile(Some(runtime)) };
    terracotta::init_context(runtime);

    http::server_main(lockfile, mode)
}

#![feature(
    const_trait_impl,
    async_fn_track_caller,
    must_not_suspend,
    negative_impls,
    int_roundings,
    deref_pure_trait
)]

extern crate core;

use chrono::{FixedOffset, TimeZone, Utc};
use std::sync::OnceLock;

pub mod controller;
pub mod easytier;
mod ports;
pub mod scaffolding;

pub static CONTEXT: OnceLock<&'static dyn Context> = OnceLock::new();

#[macro_export]
macro_rules! context {
    () => {
        $crate::CONTEXT.get().expect("Application must initialize CONTEXT before executing any core functions.")
    };
}

#[macro_export]
macro_rules! logging {
    ($prefix:expr, $($arg:tt)*) => {
        $crate::context!().log($prefix, std::format_args!($($arg)*))
    };
}

#[async_trait::async_trait]
pub trait Context: Send + Sync {
    fn log(&self, module: &str, msg: std::fmt::Arguments<'_>);

    async fn scan_minecraft_servers(&self) -> tokio::sync::oneshot::Receiver<u16>;

    async fn monitor_minecraft_server(&self, port: u16) -> tokio::sync::watch::Receiver<Option<bool>>;

    async fn broadcast_lan_world(&self, port: u16) -> tokio_util::sync::CancellationToken;

    async fn invoke_easytier(&self, arguments: &[easytier::argument::Argument]) -> anyhow::Result<Box<dyn easytier::EasyTier>>;

    fn acquire_version(&self) -> &str;

    fn acquire_easytier_version(&self) -> &str;
}

pub fn init_context<C>(context: C)
where
    C: Context + 'static,
{
    let context = Box::leak(Box::new(context));
    CONTEXT.set(context).ok().expect("Application should NOT initialize Terracotta Core twice");

    logging!(
        "UI", "Welcome using Terracotta v{}, compiled at {}. Easytier: {}. Target: {}-{}-{}-{}.",
        context.acquire_version(),
        Utc.timestamp_millis_opt(macros::compile_time!() as i64).unwrap()
            .with_timezone(&FixedOffset::east_opt(8 * 3600).unwrap())
            .format("%Y-%m-%d %H:%M:%S"),
        context.acquire_easytier_version(),
        env!("CARGO_CFG_TARGET_ARCH"),
        env!("CARGO_CFG_TARGET_VENDOR"),
        env!("CARGO_CFG_TARGET_OS"),
        env!("CARGO_CFG_TARGET_ENV"),
    );
}

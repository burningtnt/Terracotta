use terracotta::easytier;
use terracotta::easytier::EasyTier;

pub const VERSION: &str = env!("TERRACOTTA_ET_VERSION");

pub async fn invoke_easytier(arguments: &[easytier::argument::Argument]) -> anyhow::Result<Box<dyn EasyTier>> {
    todo!();
}
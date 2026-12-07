use std::io::Write;
use std::path::Path;

cfg_select! {
    target_family = "windows" => {
        mod windows;
        use windows as inner;
    }
    target_family = "unix" => {
        mod unix;
        use unix as inner;
    }
    _ => {
        compile_error!("Unsupported components.");
    }
}

pub struct Logger(inner::Logger);

impl Logger {
    pub fn new(file: &Path) -> anyhow::Result<Logger> {
        Ok(Logger(inner::Logger::new(file)?))
    }

    pub fn log(&self, module: &str, msg: std::fmt::Arguments<'_>) {
        self.0.log(module, msg);
    }

    pub fn acquire_log(&self, consumer: &mut dyn Write) -> anyhow::Result<()> {
        self.0.acquire_log(consumer)
    }
}

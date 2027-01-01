use std::path::Path;
use std::time::Duration;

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

pub enum LockState {
    Primary(PrimaryStateLarva),
    Secondary(SecondaryState),
}

impl LockState {
    pub fn new(path: &Path, timeout: Option<Duration>) -> anyhow::Result<LockState> {
        inner::new(path, timeout)
    }
}

pub struct PrimaryStateLarva(inner::PrimaryLarva);

pub struct PrimaryStateAdult {
    port: u16,
    _ref: inner::PrimaryAdult,
}

impl PrimaryStateLarva {
    pub fn mature(self, port: u16) -> anyhow::Result<PrimaryStateAdult> {
        Ok(PrimaryStateAdult { port, _ref: self.0.mature(port)? })
    }
}

impl PrimaryStateAdult {
    pub fn port(&self) -> u16 {
        self.port
    }
}

pub struct SecondaryState {
    port: u16,
    state: inner::Secondary,
}

impl SecondaryState {
    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn try_takeover(self, timeout: Option<Duration>) -> anyhow::Result<PrimaryStateLarva> {
        self.state.try_takeover(timeout)
    }
}

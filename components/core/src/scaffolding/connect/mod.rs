use std::io;
use std::num::NonZeroU8;
use std::ops::Deref;
use std::time::Duration;
use anyhow::Context;

pub mod client;
pub mod server;

pub const TIMEOUT: Duration = Duration::from_secs(10);

pub struct PacketResponseOk {
    data: Vec<u8>,
}

impl Deref for PacketResponseOk {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        &self.data
    }
}

pub struct PacketResponseFail {
    status: NonZeroU8,
    data: Vec<u8>,
}

impl Deref for PacketResponseFail {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        &self.data
    }
}

impl PacketResponseFail {
    pub fn status(&self) -> NonZeroU8 {
        self.status
    }
}

pub enum PacketResponse {
    Ok(PacketResponseOk),
    Fail(PacketResponseFail),
    DisconnectedPeacefully,
    ConnectionLost(io::Error),
    InternalException,
}

impl PacketResponse {
    pub fn new(status: u8, data: Vec<u8>) -> Self {
        match NonZeroU8::new(status) {
            Some(status) => PacketResponse::Fail(PacketResponseFail { status, data }),
            None => PacketResponse::Ok(PacketResponseOk { data }),
        }
    }

    pub fn ok(data: Vec<u8>) -> anyhow::Result<PacketResponse> {
        Ok(PacketResponse::Ok(PacketResponseOk { data }))
    }

    pub fn fail(status: u8, data: Vec<u8>) -> anyhow::Result<PacketResponse<>> {
        Ok(PacketResponse::Fail(PacketResponseFail {
            status: NonZeroU8::new(status).with_context(|| format!("Expecting non-zero status code, but found {}", status))?,
            data
        }))
    }
}

use std::io;
use std::net::{Ipv4Addr, TcpListener};

#[derive(Copy, Clone)]
pub enum PortRequest {
    ScaffoldingClient,
    ScaffoldingServer,
    Minecraft { slot: u8 },
}

impl PortRequest {
    pub fn request(self) -> io::Result<u16> {
        match self {
            PortRequest::ScaffoldingClient | PortRequest::ScaffoldingServer => bind(0),
            PortRequest::Minecraft { slot } => bind(35785 + slot as u16).or_else(|_| bind(0))
        }
    }
}

fn bind(port: u16) -> io::Result<u16> {
    Ok(TcpListener::bind((Ipv4Addr::LOCALHOST, port))?.local_addr()?.port())
}

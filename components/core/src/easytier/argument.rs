use std::net::{Ipv4Addr, SocketAddr};

#[derive(Clone, Debug)]
pub struct PortForward {
    pub local: SocketAddr,
    pub remote: SocketAddr,
    pub proto: Proto,
}

#[derive(Clone, Debug)]
pub enum Proto {
    TCP,
    UDP,
}

impl Proto {
    pub fn name(&self) -> &'static str {
        match self {
            Proto::TCP => "tcp",
            Proto::UDP => "udp"
        }
    }
}

#[derive(Clone, Debug)]
pub enum Argument {
    NoTun,
    Compression(String),
    MultiThread,
    LatencyFirst,
    EnableKcpProxy,
    NetworkName(String),
    NetworkSecret(String),
    PublicServer(String),
    Listener {
        address: SocketAddr,
        proto: Proto,
    },
    PortForward(PortForward),
    DHCP,
    HostName(String),
    IPv4(Ipv4Addr),
    TcpWhitelist(u16),
    UdpWhitelist(u16),
    P2POnly,
}
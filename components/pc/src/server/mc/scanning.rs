use crate::logging;
use crate::server::mc::acquire_addresses;
use socket2::{Domain, SockAddr, Socket, Type};
use std::io::Result;
use std::mem::MaybeUninit;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddrV4, SocketAddrV6};
use std::thread;
use std::time::Duration;
use tokio::sync::watch::{Receiver, Sender, channel};

pub fn create_mc_server(motd_filter: Box<dyn Fn(&str) -> bool + Send>) -> Receiver<u16> {
    let (tx, rx) = channel::<u16>(16);

    thread::spawn(move || run(tx, &motd_filter));
    rx
}

fn run(output: Sender<u16>, motd_filter: &dyn Fn(&str) -> bool) {
    let sockets: Vec<(Socket, IpAddr)> = acquire_addresses()
        .into_iter()
        .map(|address| match address {
            IpAddr::V4(ip) => {
                let socket = Socket::new(Domain::IPV4, Type::DGRAM, None)?;
                socket.set_reuse_address(true)?;
                socket.bind(&SockAddr::from(SocketAddrV4::new(ip.clone(), 4445)))?;
                socket.join_multicast_v4(
                    &Ipv4Addr::new(224, 0, 2, 60),
                    &Ipv4Addr::UNSPECIFIED,
                )?;
                socket.set_read_timeout(Some(Duration::from_millis(500)))?;
                socket.set_nonblocking(true)?;
                Ok((socket, address))
            }
            IpAddr::V6(ip) => {
                let socket = Socket::new(Domain::IPV6, Type::DGRAM, None)?;
                socket.set_only_v6(true)?;
                socket.set_reuse_address(true)?;
                socket.bind(&SockAddr::from(SocketAddrV6::new(ip.clone(), 4445, 0, 0)))?;
                socket.join_multicast_v6(&Ipv6Addr::new(0xff75, 0x0230, 0, 0, 0, 0, 0, 0x0060), 0)?;
                socket.set_read_timeout(Some(Duration::from_millis(500)))?;
                socket.set_nonblocking(true)?;
                Ok((socket, address))
            }
        })
        .filter_map(|r: Result<(Socket, IpAddr)>| r.ok())
        .collect();

    logging!("Server Scanner", "Starting server scanner at IP: {:?}", sockets.iter().map(|p| p.1).collect::<Vec<_>>());

    let mut buf: [MaybeUninit<u8>; _] = [MaybeUninit::uninit(); 8192];

    while !output.is_closed() {
        thread::sleep(Duration::from_millis(100));

        for (socket, _) in sockets.iter() {
            if let Ok((length, _)) = socket.recv_from(&mut buf) {
                let data = String::from_utf8_lossy(unsafe { buf[..length].assume_init_ref() });
                if let Some((port, motd)) = parse_incoming(&data) && motd_filter(&motd) {
                    if output.send(port).is_err() {
                        return;
                    }
                }
            }
        }
    }
}

fn parse_incoming(data: &str) -> Option<(u16, &str)> {
    fn make_slice<'a>(from: &'a str, begin: &str, end: &str) -> Option<&'a str> {
        let begin = from.find(begin)? + begin.len();
        let end = from[begin..].find(end)?;
        Some(&from[begin..end])
    }

    let motd = make_slice(&data, "[MOTD]", "[/MOTD]")?;
    let port: u16 = make_slice(&data, "[AD]", "[/AD]").and_then(|port| port.parse().ok())?;
    Some((port, motd))
}


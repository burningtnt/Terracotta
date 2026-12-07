use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;
use std::{io, thread};
use crate::server::mc::acquire_addresses;

pub struct FakeServer {
    _holder: Sender<()>,
}

impl FakeServer {
    pub fn create(port: u16, motd: &str) -> FakeServer {
        let (tx, rx) = mpsc::channel::<()>();
        let message: String = format!("[MOTD]{}[/MOTD][AD]{}[/AD]", motd, port);
        thread::spawn(move || run(message, rx));

        FakeServer { _holder: tx }
    }
}

fn run(message: String, signal: Receiver<()>) {
    const ADDR_V4: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(224, 0, 2, 60)), 4445);
    const ADDR_V6: SocketAddr = SocketAddr::new(IpAddr::V6(Ipv6Addr::new(0xFF75, 0x230, 0, 0, 0, 0, 0, 0x60)), 4445);

    let sockets: Vec<(UdpSocket, &'static SocketAddr)> = acquire_addresses()
        .into_iter()
        .flat_map(|address| -> io::Result<(UdpSocket, &'static SocketAddr)> {
            let socket = UdpSocket::bind((address, 0))?;
            let ip: &SocketAddr = match &address {
                IpAddr::V4(_) => {
                    socket.set_broadcast(true)?;
                    socket.set_multicast_ttl_v4(4)?;
                    socket.set_multicast_loop_v4(true)?;
                    &ADDR_V4
                }
                IpAddr::V6(_) => {
                    socket.set_multicast_loop_v6(true)?;
                    &ADDR_V6
                }
            };

            Ok((socket, ip))
        })
        .collect();

    loop {
        if let Err(mpsc::TryRecvError::Disconnected) = signal.try_recv() {
            return;
        }

        for (socket, address) in sockets.iter() {
            let _ = socket.send_to(message.as_bytes(), address);
        }

        thread::sleep(Duration::from_millis(1500));
    }
}

use crate::logging;
use crate::scaffolding::connect::{PacketResponse, TIMEOUT};
use socket2::{Domain, SockAddr, Socket, Type};
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, SocketAddr};
use std::{io, thread};
use tokio::sync::{mpsc, oneshot};

#[derive(Clone)]
pub struct ScaffoldingClient {
    channel: mpsc::Sender<PacketPromise>,
}

struct PacketPromise {
    data: Vec<u8>,
    sender: oneshot::Sender<PacketResponse>,
}

impl ScaffoldingClient {
    pub fn open(address: IpAddr, port: u16) -> io::Result<ScaffoldingClient> {
        let mut socket = Socket::new(
            match address {
                IpAddr::V4(_) => Domain::IPV4,
                IpAddr::V6(_) => Domain::IPV6,
            },
            Type::STREAM,
            None,
        )?;

        socket.set_read_timeout(Some(TIMEOUT))?;
        socket.set_write_timeout(Some(TIMEOUT))?;
        socket.connect_timeout(
            &SockAddr::from(SocketAddr::new(address, port)),
            TIMEOUT,
        )?;

        let (sender, mut receiver) = mpsc::channel::<PacketPromise>(256);

        thread::spawn(move || {
            let handle_packet =
                &mut move |mut data: Vec<u8>| -> io::Result<PacketResponse> {
                    socket.write_all(&data)?;
                    socket.flush()?;

                    let mut buf = [0u8; 5];
                    socket.read_exact(&mut buf)?;
                    let status = buf[0];
                    let body_size = u32::from_be_bytes([buf[1], buf[2], buf[3], buf[4]]) as usize;

                    data.resize(body_size, 0);
                    socket.read_exact(&mut data)?;

                    Ok(PacketResponse::new(status, data))
                };

            while let Some(packet) = receiver.blocking_recv() {
                let PacketPromise { data, sender } = packet;
                if sender.is_closed() {
                    continue;
                }
                let _ = sender.send(match handle_packet(data) {
                    Ok(response) => response,
                    Err(e) if matches!(
                        e.kind(),
                        ErrorKind::BrokenPipe | ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::NotConnected
                    ) => PacketResponse::DisconnectedPeacefully,
                    Err(e) => PacketResponse::ConnectionLost(e)
                });
            }
        });

        Ok(ScaffoldingClient {
            channel: sender,
        })
    }

    pub async fn send<P>(&self, kind: (&str, &str), encoder: P) -> PacketResponse
    where
        P: FnOnce(&mut Vec<u8>),
    {
        let (sender, receiver) = oneshot::channel();
        self.send_inner(kind, encoder, sender).await;

        match receiver.await {
            Ok(response) => {
                match &response {
                    PacketResponse::Fail(response) if response.status.get() == 255 => {
                        logging!("ScaffoldingClient", "API {}:{} invocation failed: Server response an error {}", kind.0, kind.1, String::from_utf8_lossy(&response.data));
                    }
                    PacketResponse::ConnectionLost(e) => {
                        logging!("ScaffoldingClient", "API {}:{} invocation failed: {}", kind.0, kind.1, e);
                    }
                    PacketResponse::DisconnectedPeacefully => logging!("ScaffoldingClient", "Disconnected peacefully."),
                    _ => {}
                }

                response
            }
            Err(_) => PacketResponse::InternalException
        }
    }

    async fn send_inner<P>(&self, kind: (&str, &str), encoder: P, receiver: oneshot::Sender<PacketResponse>)
    where
        P: FnOnce(&mut Vec<u8>),
    {
        let mut data: Vec<u8> = vec![];

        {
            let length = kind.0.len() + kind.1.len() + 1;
            data.push(length as u8);
            data.reserve(length);

            data.extend_from_slice(kind.0.as_bytes());
            data.push(b':');
            data.extend_from_slice(kind.1.as_bytes());
        }
        {
            let pos = data.len();
            data.resize(pos + 4, 0);

            encoder(&mut data);

            let length = data.len() - pos - size_of::<u32>();
            data[pos..pos + size_of::<u32>()].copy_from_slice(&(length as u32).to_be_bytes());
        }

        let _ = self.channel.send(PacketPromise { data, sender: receiver }).await;
    }
}

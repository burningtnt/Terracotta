use crate::scaffolding::connect::TIMEOUT;
use crate::scaffolding::session::server::protocols::Handler;
use crate::logging;
use anyhow::{Context, bail};
use socket2::{Domain, SockAddr, Socket, Type};
use std::io;
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener};
use std::sync::Arc;
use rand::TryRng;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_util::sync::CancellationToken;

pub struct Response<'a> {
    data: &'a mut Vec<u8>,
}

impl Response<'_> {
    #[inline]
    pub fn write(&mut self, buf: &[u8]) {
        self.data.extend_from_slice(buf);
    }
}

pub struct ScaffoldingServer {
    port: u16,
    cancel: CancellationToken,
}

impl ScaffoldingServer {
    pub fn open(handlers: Handler, port: u16) -> io::Result<ScaffoldingServer> {
        let socket = Socket::new(Domain::IPV4, Type::STREAM, None)?;
        socket.bind(&SockAddr::from(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port)))?;
        socket.set_read_timeout(Some(TIMEOUT))?;
        socket.set_write_timeout(Some(TIMEOUT))?;
        socket.listen(128)?;

        let port = socket.local_addr()?.as_socket().expect("IpAddress must be either v4 or v6").port();
        let listener: TcpListener = socket.into();
        listener.set_nonblocking(true)?;
        let listener = tokio::net::TcpListener::from_std(listener)?;

        let cancel = CancellationToken::new();
        let cancel2 = cancel.clone();

        tokio::spawn(async move {
            let handlers = Arc::new(handlers);

            loop {
                tokio::select! {
                    _ = cancel.cancelled() => return,
                    incoming = listener.accept() => {
                        if let Ok((mut stream, _)) = incoming {
                            let handlers = handlers.clone();
                            let cancel = cancel.clone();
                            tokio::spawn(async move {
                                let Ok(connection_id) = rand::rng().try_next_u32();
                                logging!("ScaffoldingServer", "Connection {:08X} accepted", connection_id);
                                loop {
                                    tokio::select! {
                                        _ = cancel.cancelled() => return,
                                        result = handle_request(&mut stream, &handlers) => {
                                            if let Err(e) = result {
                                                logging!("ScaffoldingServer", "Connection {:08X} lost: {:?}", connection_id, e);
                                                return;
                                            }
                                        }
                                    }
                                }
                            });
                        }
                    }
                }
            }
        });

        Ok(ScaffoldingServer { port, cancel: cancel2 })
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for ScaffoldingServer {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

async fn handle_request(stream: &mut TcpStream, handler: &Handler) -> anyhow::Result<()> {
    let mut kind = vec![0u8; stream.read_u8().await? as usize];
    stream.read_exact(&mut kind).await?;
    let kind = std::str::from_utf8(&kind)?;
    let (namespace, path) = kind.split_once(':').context("Cannot locate 'namespace:path': no :")?;
    if path.contains(':') {
        bail!("Cannot locate 'namespace:path': multiple :")
    }
    let size = stream.read_u32().await?;
    let mut request_body = Vec::new();
    stream.take(u64::from(size)).read_to_end(&mut request_body).await?;
    if request_body.len() != size as usize {
        bail!("Incomplete request body")
    }

    let mut response = Vec::with_capacity(64);
    let code = handler.handle(namespace, path, &request_body, &mut Response { data: &mut response }).await
        .unwrap_or_else(|e| {
            response.clear();
            if write!(&mut response, "{:?}", e).is_err() {
                response.clear();
                response.extend_from_slice("Exception occurred when printing error message.".as_bytes())
            }
            255
        });

    let mut head = [0u8; 5];
    head[0] = code;
    head[1..5].copy_from_slice(&u32::try_from(response.len())?.to_be_bytes());

    stream.write_all(&head).await?;
    stream.write_all(&response).await?;
    stream.flush().await?;
    Ok(())
}

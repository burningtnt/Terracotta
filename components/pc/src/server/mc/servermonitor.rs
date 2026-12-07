use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Instant;
use tokio::sync::watch::{Receiver, channel};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::Duration,
};


pub fn create_mc_monitor(port: u16) -> Receiver<Option<bool>> {
    let (sender, receiver) = channel::<Option<bool>>(None);
    tokio::spawn(async move {
        let mut last_success = Instant::now();
        loop {
            tokio::select! {
                _ = sender.closed() => {},
                result = connect(port) => {
                    if result.unwrap_or(false) || last_success.elapsed() < Duration::from_secs(5) {
                        let _ = sender.send(Some(true));
                        last_success = Instant::now();
                    } else {
                        let _ = sender.send(Some(false));
                    }
                }
            }
        }
    });
    receiver
}

async fn connect(port: u16) -> anyhow::Result<bool> {
    let mut stream = TcpStream::connect(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))).await?;
    stream.write_all(&[0xFE]).await?;
    let mut first = [0u8; 1];
    stream.read_exact(&mut first).await?;
    Ok(first[0] == 0xFF)
}

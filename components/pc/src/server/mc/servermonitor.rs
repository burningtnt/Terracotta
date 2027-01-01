use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Instant;
use tokio::sync::watch::{Receiver, channel};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::Duration,
};


pub fn new(port: u16) -> Receiver<Option<bool>> {
    let (sender, receiver) = channel::<Option<bool>>(None);
    tokio::spawn(async move {
        let mut last_success = Instant::now();
        let mut interval = tokio::time::interval(Duration::from_secs(1));
        loop {
            tokio::select! {
                _ = sender.closed() => return,
                _ = interval.tick() => {
                    if matches!(tokio::time::timeout(Duration::from_secs(1), connect(port)).await, Ok(Ok(true))) {
                        last_success = Instant::now();
                    }
                    let alive = last_success.elapsed() < Duration::from_secs(5);
                    if sender.send(Some(alive)).is_err() || !alive {
                        return;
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

pub(crate) mod protocols;

use crate::controller::{AppState, AppStateCapture, ExceptionType, Room};
use crate::easytier::argument::Argument;
use crate::ports::PortRequest;
use crate::scaffolding::connect::server::ScaffoldingServer;
use crate::scaffolding::profile::{Profile, ServerProfileStorage};
use crate::scaffolding::session::default_arguments;
use crate::{context, logging};
use std::net::Ipv4Addr;
use futures_util::FutureExt;
use tokio::select;
use crate::scaffolding::session::server::protocols::Handler;

pub enum HostSession {
    Tier0,
    Tier1,
    Tier2(HostSessionTier2),
}

pub struct HostSessionTier2 {
    port: u16,
    profiles: ServerProfileStorage,
}

impl HostSessionTier2 {
    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn profiles(&self) -> impl Iterator<Item=&'_ Profile> {
        self.profiles.profiles()
    }
    
    pub fn profile_version(&self) -> u32 {
        self.profiles.version()
    }
}

impl HostSession {
    pub async fn begin(
        capture: AppStateCapture,
        room: Room,
        machine_id: String,
        name: String,
        vendor: String,
        public_servers: Vec<String>,
    ) {
        let Some(container) = capture.try_capture().await else { return };
        container.set(AppState::Host {
            room: room.clone(),
            session: HostSession::Tier0,
        });

        tokio::spawn(async move {
            let mc_port = {
                let mut receiver = context!().scan_minecraft_servers().await;

                if !receiver.changed().await.is_ok() {
                    return;
                }

                *receiver.borrow_and_update()
            };

            let mut watchdog = context!().monitor_minecraft_server(mc_port).await;
            select! {
                _ = Self::server_daemon(capture.clone(), room, machine_id, name, vendor, public_servers, mc_port) => {},
                _ = capture.cancel_token_owned() => {},
                _ = FutureExt::map(watchdog.wait_for(|v| matches!(v, Some(false))), |_| ()) => {
                    if let Some(container) = capture.try_capture().await {
                        container.set(AppState::Exception { kind: ExceptionType::MinecraftServerClosed });
                    }
                },
            }
        });
    }

    async fn server_daemon(
        capture: AppStateCapture,
        room: Room,
        machine_id: String,
        name: String,
        vendor: String,
        public_servers: Vec<String>,
        mc_port: u16,
    ) {
        let Some(container) = capture.try_capture().await else { return };
        let capture = container.set(AppState::Host {
            room: room.clone(),
            session: HostSession::Tier1,
        });

        let scaffolding_port = match PortRequest::ScaffoldingServer.request() {
            Ok(scaffolding_port) => scaffolding_port,
            Err(e) => {
                logging!("ScaffoldingGuest", "Cannot start scaffolding server: {}", e);
                if let Some(container) = capture.try_capture().await {
                    container.set(AppState::Exception { kind: ExceptionType::ServerCannotLaunch });
                }
                return;
            }
        };

        let scaffolding_port = match ScaffoldingServer::open(Handler::new(capture.clone()), scaffolding_port) {
            Ok(server) => server,
            Err(e) => {
                logging!("ScaffoldingHost", "Cannot launch scaffolding server: {:?}", e);

                if let Some(container) = capture.try_capture().await {
                    container.set(AppState::Exception { kind: ExceptionType::ServerCannotLaunch });
                }
                return;
            }
        };

        let mut args = default_arguments(&room, public_servers);
        args.push(Argument::HostName(format!("scaffolding-mc-server-{}", scaffolding_port.port())));
        args.push(Argument::IPv4(Ipv4Addr::new(10, 144, 144, 1)));
        args.push(Argument::TcpWhitelist(scaffolding_port.port()));
        args.push(Argument::TcpWhitelist(mc_port));
        args.push(Argument::UdpWhitelist(mc_port));
        let Ok(easytier) = context!().invoke_easytier(&args).await else {
            if let Some(container) = capture.try_capture().await {
                container.set(AppState::Exception { kind: ExceptionType::EasyTierCrashed { is_host: true} });
            }
            return;
        };

        let Some(container) = capture.try_capture().await else { return };
        let capture = container.set(AppState::Host {
            room: room.clone(),
            session: HostSession::Tier2(HostSessionTier2 {
                port: mc_port,
                profiles: ServerProfileStorage::new(machine_id, name, vendor),
            }),
        });

        easytier.stopped().await;
        if let Some(container) = capture.try_capture().await {
            container.set(AppState::Exception { kind: ExceptionType::EasyTierCrashed { is_host: true} });
        }
    }
}
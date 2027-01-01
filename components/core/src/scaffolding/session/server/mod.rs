pub(crate) mod protocols;

use crate::controller::{AppState, AppStateCapture, ExceptionType, Room};
use crate::easytier::argument::Argument;
use crate::ports::PortRequest;
use crate::scaffolding::connect::server::ScaffoldingServer;
use crate::scaffolding::profile::{Profile, ServerProfileStorage, TypedProfile};
use crate::scaffolding::session::default_arguments;
use crate::scaffolding::session::server::protocols::Handler;
use crate::{context, logging};
use std::net::Ipv4Addr;
use tokio::select;
use tokio::sync::oneshot;

pub enum HostSession {
    Tier0(HostSessionTier0),
    Tier1,
    Tier2(HostSessionTier2),
}

pub struct HostSessionTier0 {
    // TODO: Dirty implementation!
    scanned_port: Option<oneshot::Sender<u16>>,
}

impl HostSessionTier0 {
    pub fn set_port(&mut self, port: u16) {
        if let Some(sender) = self.scanned_port.take() {
            let _ = sender.send(port);
        }
    }
}

pub struct HostSessionTier2 {
    port: u16,
    profiles: ServerProfileStorage,
}

impl HostSessionTier2 {
    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn local_profile(&self) -> &Profile {
        self.profiles.local_profile()
    }

    pub fn remote_profiles(&self) -> impl Iterator<Item=TypedProfile<&Profile>> {
        self.profiles.remote_profiles()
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
        let (bypass_sender, bypass_receiver) = oneshot::channel();

        let Some(container) = capture.try_capture().await else { return };
        container.set(AppState::Host {
            room: room.clone(),
            session: HostSession::Tier0(HostSessionTier0 { scanned_port: Some(bypass_sender) }),
        });

        tokio::spawn(async move {
            let mc_port = select! {
                Ok(mc_port) = bypass_receiver => mc_port,
                Ok(mc_port) = context!().scan_minecraft_servers().await => mc_port,
                else => return,
            };

            let mut watchdog = context!().monitor_minecraft_server(mc_port).await;
            select! {
                _ = Self::server_daemon(capture.clone(), room, machine_id, name, vendor, public_servers, mc_port) => {},
                _ = capture.cancel_token_owned() => {},
                _ = futures_util::FutureExt::map(watchdog.wait_for(|v| matches!(v, Some(false))), |_| ()) => {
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

        let scaffolding = match ScaffoldingServer::open(Handler::new(capture.clone()), scaffolding_port) {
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
        args.push(Argument::HostName(format!("scaffolding-mc-server-{}", scaffolding.port())));
        args.push(Argument::IPv4(Ipv4Addr::new(10, 144, 144, 1)));
        args.push(Argument::TcpWhitelist(scaffolding.port()));
        args.push(Argument::TcpWhitelist(mc_port));
        args.push(Argument::UdpWhitelist(mc_port));

        let Ok(easytier) = context!().invoke_easytier(&args).await
            .inspect_err(|err| logging!("ScaffoldingHost", "Cannot launch easytier: {:?}", err)) else {
            if let Some(container) = capture.try_capture().await {
                container.set(AppState::Exception { kind: ExceptionType::EasyTierCrashed { is_host: true } });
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

        let stopped = easytier.stopped();
        tokio::pin!(stopped);
        loop {
            select! {
                _ = &mut stopped => break,
                _ = tokio::time::sleep(std::time::Duration::from_secs(5)) => {
                    let Some(mut container) = capture.try_capture().await else { return };
                    let AppState::Host { session: HostSession::Tier2(tier2), .. } = &mut *container else { return };
                    tier2.profiles.expire_guests();
                }
            }
        }
        drop(scaffolding);
        if let Some(container) = capture.try_capture().await {
            container.set(AppState::Exception { kind: ExceptionType::EasyTierCrashed { is_host: true } });
        }
    }
}

use crate::controller::{AppState, AppStateCapture, ConnectionDifficulty, ExceptionType, Room};
use crate::easytier::argument::{Argument, PortForward, Proto};
use crate::easytier::{EasyTier, EasyTierMember};
use crate::ports::PortRequest;
use crate::scaffolding::connect::PacketResponse;
use crate::scaffolding::connect::client::ScaffoldingClient;
use crate::scaffolding::profile::{ClientProfileStorage, Profile, ProfileKind};
use crate::scaffolding::session::default_arguments;
use crate::{context, easytier, logging};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddrV4, SocketAddrV6};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::DropGuard;

pub enum ClientSession {
    Tier0,
    Tier1(ClientSessionTier1),
    Tier2(ClientSessionTier2),
}

pub struct ClientSessionTier1 {
    difficulty: ConnectionDifficulty,
}

impl ClientSessionTier1 {
    pub fn difficulty(&self) -> &ConnectionDifficulty {
        &self.difficulty
    }
}

pub struct ClientSessionTier2 {
    port: u16,
    _fake_server: DropGuard,
    profiles: ClientProfileStorage,
}

impl ClientSessionTier2 {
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

impl ClientSession {
    pub async fn connect(
        capture: AppStateCapture,
        room: Room,
        machine_id: String,
        name: String,
        vendor: String,
        public_servers: Vec<String>,
    ) {
        let Some(container) = capture.try_capture().await else { return };
        let capture = container.set(AppState::Guest {
            room: room.clone(),
            session: ClientSession::Tier0,
        });
        tokio::spawn(async move {
            // Stage 0: Initialize easytier

            let mut arguments = default_arguments(&room, public_servers);
            arguments.push(Argument::DHCP);
            arguments.push(Argument::TcpWhitelist(0));
            arguments.push(Argument::UdpWhitelist(0));
            let Ok(easytier) = context!().invoke_easytier(&arguments).await else {
                return raise(capture, ExceptionType::EasyTierCrashed { is_host: false}).await;
            };

            tokio::select! {
                _ = capture.cancel_token_owned() => {},
                _ = Self::tier1(capture.clone(), machine_id, name, vendor, easytier.as_ref()) => {}
                _ = easytier.stopped() => raise(capture, ExceptionType::EasyTierCrashed { is_host: false}).await,
            }
        });
    }

    async fn tier1(capture: AppStateCapture, machine_id: String, name: String, vendor: String, easytier: &dyn EasyTier) {
        // Stage 1: Wait for easytier to initialize the network and locate Scaffolding Server

        let (local_nat, server_nat, server_address, scaffolding_remote) = 'local_port: {
            for _ in 0..5 {
                tokio::time::sleep(Duration::from_secs(3)).await;

                let members = match easytier.get_players().await {
                    Ok(member) => member,
                    Err(e) => {
                        logging!("ScaffoldingGuest", "Cannot execute easytier::get_players: {:?}", e);
                        continue;
                    }
                };

                let mut local_nat = None;
                let mut server_nat = None;
                let mut server_address = None;
                let mut server_port = None;
                for EasyTierMember { hostname, address, is_local, nat } in members {
                    if is_local {
                        local_nat = Some(nat);
                    } else if let Some(address) = address &&
                        let Some(port) = hostname.strip_prefix("scaffolding-mc-server-").and_then(|v| u16::from_str(v).ok())
                    {
                        server_nat = Some(nat);
                        server_address = Some(address);
                        server_port = Some(port);
                    }
                }

                if let Some(local_nat) = local_nat &&
                    let Some(server_nat) = server_nat &&
                    let Some(server_port) = server_port &&
                    let Some(server_address) = server_address
                {
                    break 'local_port (local_nat, server_nat, server_address, server_port);
                }
            }

            logging!("ScaffoldingGuest", "Cannot find scaffolding server.");
            return raise(capture, ExceptionType::ConnectionCannotEstablish).await;
        };

        let difficulty = easytier::calc_conn_difficulty(&local_nat, &server_nat);
        logging!("ScaffoldingGuest", "Scaffolding Server is at {}:{}, connection difficulty = {:?}", server_address, scaffolding_remote, difficulty);

        let Some(container) = capture.try_capture().await else { return };
        container.update(|state| {
            let AppState::Guest { session, .. } = state else { unreachable!() };
            *session = ClientSession::Tier1(ClientSessionTier1 { difficulty });
        });

        // Stage 2: Connect to Scaffolding Server

        let scaffolding_local = match PortRequest::ScaffoldingClient.request() {
            Ok(scaffolding_local) => scaffolding_local,
            Err(e) => {
                logging!("ScaffoldingGuest", "Cannot connect to scaffolding server: {}", e);
                return raise(capture, ExceptionType::ConnectionLost).await;
            }
        };

        if let Err(e) = easytier.add_port_forward(&[PortForward {
            local: SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, scaffolding_local).into(),
            remote: SocketAddrV4::new(server_address, scaffolding_remote).into(),
            proto: Proto::TCP,
        }]).await {
            logging!("ScaffoldingGuest", "Cannot create a port-forward {} -> {} for Scaffolding Connection: {:?}", scaffolding_local, scaffolding_remote, e);
            return raise(capture, ExceptionType::EasyTierCrashed { is_host: false}).await;
        }

        let session = 'session: {
            for _ in 0..60 {
                tokio::time::sleep(Duration::from_secs(4)).await;

                const FINGERPRINT: [u8; 16] = [0x41, 0x57, 0x48, 0x44, 0x86, 0x37, 0x40, 0x59, 0x57, 0x44, 0x92, 0x43, 0x96, 0x99, 0x85, 0x01];

                if let Ok(session) = ScaffoldingClient::open(IpAddr::V4(Ipv4Addr::LOCALHOST), scaffolding_local) &&
                    let PacketResponse::Ok(response) = session.send(("c", "ping"), |body| body.extend_from_slice(&FINGERPRINT)).await &&
                    response.len() == 16 && FINGERPRINT.eq(&*response)
                {
                    logging!("ScaffoldingGuest", "Scaffolding Server has been verified.");

                    let session = Arc::new(session);

                    let mut session2 = session.clone();
                    let capture = capture.clone();
                    let machine_id = machine_id.clone();
                    let name = name.clone();
                    let vendor = vendor.clone();
                    tokio::spawn(async move {
                        let mut interval = tokio::time::interval(Duration::from_secs(10));
                        loop {
                            interval.tick().await;
                            match Arc::try_unwrap(session2) {
                                Ok(_) => return,
                                Err(session) => session2 = session,
                            }

                            let PacketResponse::Ok(_) = session2.send(("c", "player_ping"), |body| {
                                serde_json::to_writer(body, &serde_json::json!({
                                    "machine_id": machine_id,
                                    "name": name,
                                    "vendor": vendor
                                })).expect("Vec's io::Write implementation should never fail.");
                            }).await else {
                                return raise(capture, ExceptionType::ScaffoldingInternalException).await;
                            };
                        }
                    });

                    break 'session session;
                }
            }

            logging!("ScaffoldingGuest", "Cannot connect to scaffolding server: Failed after 60x retries.");
            return raise(capture, ExceptionType::ConnectionCannotEstablish).await;
        };

        // Stage 3: Setup Minecraft connection
        let host_hash = {
            let PacketResponse::Ok(response) = session.send(("c", "player_profiles_list"), |_| {}).await else {
                return raise(capture, ExceptionType::ScaffoldingInternalException).await;
            };

            let Some(profile) = serde_json::from_slice::<Vec<Profile>>(&response)
                .ok()
                .and_then(
                    |profiles| profiles.into_iter()
                        .find(|profile| profile.kind() == ProfileKind::Host)
                ) else {
                logging!("ScaffoldingGuest", "Cannot fetch player profiles: illegal json response {}", String::from_utf8_lossy(&response));
                return raise(capture, ExceptionType::ScaffoldingInternalException).await;
            };

            let hash = profile.machine_id().as_bytes().iter().fold(
                0xcbf29ce484222325u64,
                |hash, &byte| (hash ^ byte as u64).wrapping_mul(0x100000001b3),
            );
            (hash ^ (hash >> 32) ^ (hash >> 16) ^ (hash >> 8)) as u8
        };

        let mc_remote = if let PacketResponse::Ok(response) = session.send(("c", "server_port"), |_| {}).await
            && response.len() == 2
        {
            u16::from_be_bytes([response[0], response[1]])
        } else {
            logging!("ScaffoldingGuest", "Cannot connect to scaffolding server: Cannot access server_port");
            return raise(capture, ExceptionType::ConnectionLost).await;
        };

        let mc_local = match (PortRequest::Minecraft { slot: host_hash }.request()) { // Port are computed based on the server to make address-based mods happy
            Ok(mc_local) => mc_local,
            Err(e) => {
                logging!("ScaffoldingGuest", "Cannot connect to scaffolding server: {}", e);
                return raise(capture, ExceptionType::ConnectionLost).await;
            }
        };

        if let Err(e) = easytier.add_port_forward(&[
            PortForward {
                local: SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, mc_local).into(),
                remote: SocketAddrV4::new(server_address, mc_remote).into(),
                proto: Proto::TCP,
            },
            PortForward {
                local: SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, mc_local).into(),
                remote: SocketAddrV4::new(server_address, mc_remote).into(),
                proto: Proto::UDP,
            },
            PortForward {
                local: SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, mc_local, 0, 0).into(),
                remote: SocketAddrV4::new(server_address, mc_remote).into(),
                proto: Proto::TCP,
            },
            PortForward {
                local: SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, mc_local, 0, 0).into(),
                remote: SocketAddrV4::new(server_address, mc_remote).into(),
                proto: Proto::UDP,
            },
        ]).await {
            logging!("ScaffoldingGuest", "Cannot create a port-forward {} -> {} for Minecraft Connection: {:?}", mc_local, mc_remote, e);
            return raise(capture, ExceptionType::EasyTierCrashed { is_host: false}).await;
        }

        let _ = easytier.add_port_forward(&[ // Optional tunnels to make UDP-based mods happy
            PortForward {
                local: SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, mc_remote).into(),
                remote: SocketAddrV4::new(server_address, mc_remote).into(),
                proto: Proto::UDP,
            },
            PortForward {
                local: SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, mc_remote, 0, 0).into(),
                remote: SocketAddrV4::new(server_address, mc_remote).into(),
                proto: Proto::UDP,
            },
        ]).await;

        // Stage 5: Update global state
        let broadcast = context!().broadcast_lan_world(mc_local).await.drop_guard();
        let profiles = ClientProfileStorage::new(machine_id.clone(), name.clone(), vendor.clone());

        let Some(container) = capture.try_capture().await else { return };
        container.update(move |state| {
            let AppState::Guest { session, .. } = state else { unreachable!() };
            *session = ClientSession::Tier2(ClientSessionTier2 { port: mc_local, _fake_server: broadcast, profiles })
        });

        // Stage 6: Update player list

        let mut interval = tokio::time::interval(Duration::from_secs(10));
        loop {
            let PacketResponse::Ok(response) = session.send(("c", "player_profiles_list"), |_| {}).await else {
                return raise(capture, ExceptionType::ScaffoldingInternalException).await;
            };

            let server_profiles = match serde_json::from_slice::<Vec<Profile>>(&response) {
                Ok(profiles) => profiles,
                Err(_) => {
                    logging!("ScaffoldingGuest", "Cannot fetch player profiles: illegal json response {}", String::from_utf8_lossy(&response));
                    return raise(capture, ExceptionType::ScaffoldingInternalException).await;
                }
            };


            let result = {
                let Some(mut container) = capture.try_capture().await else { return };
                let AppState::Guest { session: ClientSession::Tier2(ClientSessionTier2 { profiles: client_profiles, .. }), .. } = &mut *container else { unreachable!() };
                client_profiles.set(&server_profiles)
            };
            if let Err(e) = result {
                logging!("ScaffoldingGuest", "Received illegal player information: {:?}", e);
                return raise(capture, ExceptionType::ScaffoldingInternalException).await;
            }

            interval.tick().await;
        }
    }
}

async fn raise(capture: AppStateCapture, kind: ExceptionType) {
    if let Some(container) = capture.try_capture().await {
        container.set(AppState::Exception { kind });
    };
}
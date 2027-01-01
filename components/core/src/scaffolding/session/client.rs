use crate::controller::{AppState, AppStateCapture, ConnectionDifficulty, ExceptionType, Room};
use crate::easytier::argument::{Argument, PortForward, Proto};
use crate::easytier::{EasyTier, EasyTierMember};
use crate::ports::PortRequest;
use crate::scaffolding::connect::{PacketResponse, PacketResponseOk};
use crate::scaffolding::connect::client::ScaffoldingClient;
use crate::scaffolding::profile::{ClientProfileStorage, Profile, ProfileKind, TypedProfile};
use crate::scaffolding::session::default_arguments;
use crate::{context, easytier, logging};
use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddrV4, SocketAddrV6};
use std::str::FromStr;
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

    pub fn local_profile(&self) -> &Profile {
        self.profiles.local_profile()
    }

    pub fn host_profile(&self) -> &Profile {
        self.profiles.host_profile()
    }

    pub fn guest_profiles(&self) -> &[Profile] {
        self.profiles.guest_profiles()
    }

    pub fn remote_profiles(&self) -> impl Iterator<Item=TypedProfile<&Profile>> {
        std::iter::once(TypedProfile { profile: self.host_profile(), kind: ProfileKind::Host })
            .chain(self.guest_profiles().iter().map(|profile| TypedProfile { profile, kind: ProfileKind::Guest }))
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

            let result = tokio::select! {
                _ = capture.cancel_token_owned() => return,
                result = Self::tier1(&capture, machine_id, name, vendor, easytier.as_ref()) => result,
                _ = easytier.stopped() => Err(ExceptionType::EasyTierCrashed { is_host: false }),
            };
            if let Err(kind) = result {
                raise(capture, kind).await;
            }
        });
    }

    async fn tier1(
        capture: &AppStateCapture,
        machine_id: String,
        name: String,
        vendor: String,
        easytier: &dyn EasyTier,
    ) -> Result<(), ExceptionType> {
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
            return Err(ExceptionType::ConnectionCannotEstablish);
        };

        let difficulty = easytier::calc_conn_difficulty(&local_nat, &server_nat);
        logging!("ScaffoldingGuest", "Scaffolding Server is at {}:{}, connection difficulty = {:?}", server_address, scaffolding_remote, difficulty);

        let Some(container) = capture.try_capture().await else { return Ok(()) };
        container.update(|state| {
            let AppState::Guest { session, .. } = state else { unreachable!() };
            *session = ClientSession::Tier1(ClientSessionTier1 { difficulty });
        });

        // Stage 2: Connect to Scaffolding Server

        let scaffolding_local = match PortRequest::ScaffoldingClient.request() {
            Ok(scaffolding_local) => scaffolding_local,
            Err(e) => {
                logging!("ScaffoldingGuest", "Cannot connect to scaffolding server: {}", e);
                return Err(ExceptionType::ConnectionLost);
            }
        };

        if let Err(e) = easytier.add_port_forward(&[PortForward {
            local: SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, scaffolding_local).into(),
            remote: SocketAddrV4::new(server_address, scaffolding_remote).into(),
            proto: Proto::TCP,
        }]).await {
            logging!("ScaffoldingGuest", "Cannot create a port-forward {} -> {} for Scaffolding Connection: {:?}", scaffolding_local, scaffolding_remote, e);
            return Err(ExceptionType::EasyTierCrashed { is_host: false});
        }

        let session = 'session: {
            for _ in 0..60 {
                tokio::time::sleep(Duration::from_secs(4)).await;

                const FINGERPRINT: [u8; 16] = [0x41, 0x57, 0x48, 0x44, 0x86, 0x37, 0x40, 0x59, 0x57, 0x44, 0x92, 0x43, 0x96, 0x99, 0x85, 0x01];

                let Ok(session) = ScaffoldingClient::open(IpAddr::V4(Ipv4Addr::LOCALHOST), scaffolding_local) else {
                    continue;
                };
                match request(&session, "ping", &FINGERPRINT).await {
                    Ok(body) if *body == FINGERPRINT => {
                        logging!("ScaffoldingGuest", "Scaffolding Server has been verified.");
                        break 'session session;
                    }
                    Ok(_) => return Err(ExceptionType::ScaffoldingInternalException),
                    Err(ExceptionType::MinecraftServerClosed | ExceptionType::ConnectionLost) => continue,
                    Err(kind) => return Err(kind),
                }
            }

            logging!("ScaffoldingGuest", "Cannot connect to scaffolding server: Failed after 60x retries.");
            return Err(ExceptionType::ConnectionCannotEstablish);
        };

        // Stage 3: Setup Minecraft connection
        let local = Profile::new(machine_id.clone(), name, vendor);
        let heartbeat = serde_json::to_vec(&local).expect("Profile serialization cannot fail");
        let (host, guests) = fetch_profiles(&session, &heartbeat, &machine_id, None).await?;
        let host_id = host.machine_id().to_owned();

        let host_hash = {
            let hash = host_id.as_bytes().iter().fold(
                0xcbf29ce484222325u64,
                |hash, &byte| (hash ^ byte as u64).wrapping_mul(0x100000001b3),
            );
            (hash ^ (hash >> 32) ^ (hash >> 16) ^ (hash >> 8)) as u8
        };
        let profiles = ClientProfileStorage::new(host, guests, local);

        let response = request(&session, "server_port", &[]).await?;
        let Ok(bytes) = response.as_ref().try_into() else {
            return Err(ExceptionType::ScaffoldingInternalException);
        };
        let mc_remote = u16::from_be_bytes(bytes);

        let mc_local = match (PortRequest::Minecraft { slot: host_hash }.request()) { // Port are computed based on the server to make address-based mods happy
            Ok(mc_local) => mc_local,
            Err(e) => {
                logging!("ScaffoldingGuest", "Cannot connect to scaffolding server: {}", e);
                return Err(ExceptionType::ConnectionLost);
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
            return Err(ExceptionType::EasyTierCrashed { is_host: false});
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

        let Some(container) = capture.try_capture().await else { return Ok(()) };
        container.update(move |state| {
            let AppState::Guest { session, .. } = state else { unreachable!() };
            *session = ClientSession::Tier2(ClientSessionTier2 { port: mc_local, _fake_server: broadcast, profiles })
        });

        // Stage 6: Update player list

        let mut interval = tokio::time::interval(Duration::from_secs(5));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        interval.tick().await;
        loop {
            interval.tick().await;
            let (_, guests) = fetch_profiles(&session, &heartbeat, &machine_id, Some(&host_id)).await?;
            let Some(mut container) = capture.try_capture().await else { return Ok(()) };
            let AppState::Guest { session: ClientSession::Tier2(tier2), .. } = &mut *container else { unreachable!() };
            tier2.profiles.set(guests);
        }
    }
}

async fn request(client: &ScaffoldingClient, path: &str, payload: &[u8]) -> Result<PacketResponseOk, ExceptionType> {
    match client.send(("c", path), |body| body.extend_from_slice(payload)).await {
        PacketResponse::Ok(body) => Ok(body),
        PacketResponse::DisconnectedPeacefully => Err(ExceptionType::MinecraftServerClosed),
        PacketResponse::ConnectionLost(_) => Err(ExceptionType::ConnectionLost),
        PacketResponse::InternalException => Err(ExceptionType::ScaffoldingInternalException),
        PacketResponse::Fail(error) => Err(match (path, error.status().get()) {
            ("server_port", 32) => ExceptionType::MinecraftServerClosed,
            // v0.4.2 reports a closed room as a handler error.
            (_, 255) if path != "ping" &&
                String::from_utf8_lossy(&error).contains("IllegalStateException: Expecting HostOk.") => {
                ExceptionType::MinecraftServerClosed
            }
            _ => ExceptionType::ScaffoldingInternalException,
        }),
    }
}

async fn fetch_profiles(
    client: &ScaffoldingClient,
    heartbeat: &[u8],
    machine_id: &str,
    expected_host: Option<&str>,
) -> Result<(Profile, Vec<Profile>), ExceptionType> {
    request(client, "player_ping", heartbeat).await?;
    let response = request(client, "player_profiles_list", &[]).await?;
    let invalid = |reason: &str| {
        logging!("ScaffoldingGuest", "Invalid player profiles: {}", reason);
        ExceptionType::ScaffoldingInternalException
    };
    let profiles = serde_json::from_slice::<Vec<TypedProfile>>(&response).map_err(|e| invalid(&e.to_string()))?;
    let mut ids = HashSet::with_capacity(profiles.len());
    if profiles.iter().any(|p| !ids.insert(p.profile.machine_id())) {
        return Err(invalid("Duplicate machine ID"));
    }
    let mut host = None;
    let mut guests = Vec::with_capacity(profiles.len().saturating_sub(1));
    for TypedProfile { profile, kind } in profiles {
        match kind {
            ProfileKind::Host => {
                if host.is_some() {
                    return Err(invalid("Multiple host profiles"));
                }
                if profile.machine_id() == machine_id {
                    return Err(invalid("Host and local machine IDs conflict"));
                }
                if expected_host.is_some_and(|id| id != profile.machine_id()) {
                    return Err(invalid("Host machine ID changed"));
                }
                host = Some(profile);
            }
            ProfileKind::Guest if profile.machine_id() != machine_id => guests.push(profile),
            ProfileKind::Guest => {}
        }
    }
    Ok((host.ok_or_else(|| invalid("Missing host profile"))?, guests))
}

async fn raise(capture: AppStateCapture, kind: ExceptionType) {
    if let Some(container) = capture.try_capture().await {
        container.set(AppState::Exception { kind });
    };
}

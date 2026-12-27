use anyhow::Context;
use easytier::common::config::{ConfigFileControl, ConfigFilePermission, TomlConfigLoader};
use easytier::common::global_ctx::GlobalCtxEvent;
use easytier::launcher::NetworkInstance;
use easytier::proto::api::config::{ConfigPatchAction, InstanceConfigPatch, PatchConfigRequest, PortForwardPatch};
use easytier::proto::api::instance::{ListRouteRequest, ShowNodeInfoRequest};
use easytier::proto::common::{PortForwardConfigPb, SocketType};
use easytier::proto::rpc_types::controller::BaseController;
use easytier::rpc_service::InstanceRpcService;
use std::iter::once;
use std::mem;
use std::net::Ipv4Addr;
use std::pin::Pin;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;
use terracotta::easytier::argument::{Argument, PortForward, Proto};
use terracotta::easytier::{EasyTier, EasyTierMember, NatType};
use tokio::runtime::Runtime;
use tokio::select;
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc::Sender;
use tokio_util::sync::CancellationToken;
use toml::{Table, Value};
use terracotta::logging;

pub const VERSION: &str = env!("TERRACOTTA_ET_VERSION");

pub struct TunConfiguration {
    pub address: Ipv4Addr,
    pub network_length: u8,
    pub proxy_cidrs: Vec<String>,
}

pub type TunFd = Option<i32>;
pub type TunFdConfigurator = Arc<dyn Fn(TunConfiguration) -> Pin<Box<dyn Future<Output=TunFd> + Send>> + Send + Sync>;

struct EasyTierInstance {
    event_receiver: broadcast::Receiver<GlobalCtxEvent>,
    runtime: Option<Runtime>,
    service: Arc<dyn InstanceRpcService>,
}

pub async fn invoke_easytier(
    arguments: &[Argument],
    tun_fd_callback: Option<TunFdConfigurator>,
) -> anyhow::Result<Box<dyn EasyTier>> {
    let configuration = toml::to_string(&Value::Table(make_configuration_table(arguments)))?;
    let mut instance = NetworkInstance::new(
        TomlConfigLoader::new_from_str(&configuration)?,
        ConfigFileControl {
            path: None,
            permission: ConfigFilePermission::from(0u8),
        },
    );
    let mut event_receiver = instance.start().context("Cannot launch EasyTier.")?;

    let service = 'service: {
        for _ in 0..20 {
            if let Some(service) = instance.get_api_service() {
                break 'service service;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }

        if let Some(notifier) = instance.get_stop_notifier() {
            notifier.notify_one();
        }
        anyhow::bail!("Cannot access API service: EasyTier failed to launch in 10s");
    };

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .thread_name("easytier-worker")
        .worker_threads(1)
        .enable_all()
        .build()?;

    if let Some(tun_fd_callback) = tun_fd_callback {
        runtime.spawn(spawn_tun_fd_configurator(service.clone(), tun_fd_callback, instance.get_tun_fd_sender().context("Cannot access tun_fd_sender.")?));
    }

    {
        let mut event_receiver = replace(event_receiver.resubscribe(), &mut event_receiver);
        tokio::spawn(async move {
            loop {
                match event_receiver.recv().await {
                    Ok(GlobalCtxEvent::PeerAdded(peer)) => logging!("EasyTier", "[{:08X}] new peer added", peer),
                    Ok(GlobalCtxEvent::PeerRemoved(peer)) => logging!("EasyTier", "[{:08X}] new peer removed", peer),
                    Ok(GlobalCtxEvent::PeerConnAdded(conn_info)) => logging!("EasyTier", "[{:08X}] new peer connection added", conn_info.peer_id),
                    Ok(GlobalCtxEvent::PeerConnRemoved(conn_info)) => logging!("EasyTier", "[{:08X}] new peer connection lost", conn_info.peer_id),
                    Ok(_) => {},
                    Err(RecvError::Closed) if let Some(message) = instance.get_latest_error_msg() => logging!("Easytier", "Error: {}", message),
                    Err(RecvError::Closed) => logging!("Easytier", "Instance closed peacefully"),
                    Err(RecvError::Lagged(_)) => {},
                }
            }
        });
    }

    Ok(Box::new(EasyTierInstance { event_receiver, service, runtime: Some(runtime) }))
}

fn replace<T>(new: T, legacy: &mut T) -> T {
    mem::replace(legacy, new)
}

async fn option<F, R>(f: F) -> anyhow::Result<R>
where
    F: AsyncFnOnce() -> anyhow::Result<R>,
{
    f().await
}

async fn spawn_tun_fd_configurator(
    service: Arc<dyn InstanceRpcService>,
    tun_fd_callback: TunFdConfigurator,
    tun_fd: Sender<TunFd>,
) {
    let mut p_address = None;
    let mut p_proxy_cidrs = None;
    let mut p_cancellation = CancellationToken::new();

    loop {
        let address = option(async || {
            let address = service.get_peer_manage_service()
                .show_node_info(BaseController::default(), ShowNodeInfoRequest::default()).await?
                .node_info.context("??? You don't have node_info ???")?
                .ipv4_addr
                .parse::<cidr::Ipv4Inet>()?;
            Ok((address.address(), address.network_length()))
        }).await.ok();

        let proxy_cidrs = option(async || Ok(service.get_peer_manage_service()
            .list_route(BaseController::default(), ListRouteRequest::default()).await?
            .routes
            .into_iter()
            .flat_map(|route| route.proxy_cidrs)
            .collect::<Vec<_>>())
        ).await.ok();

        if (p_address != address || p_proxy_cidrs != proxy_cidrs) &&
            let Some((address, network_length)) = address &&
            let Some(proxy_cidrs) = &proxy_cidrs
        {
            p_cancellation.cancel();
            p_cancellation = CancellationToken::new();

            let p_cancellation = p_cancellation.clone();
            let tun_fd_callback = tun_fd_callback.clone();
            let proxy_cidrs = proxy_cidrs.clone();
            let tun_fd = tun_fd.clone();
            tokio::spawn(async move {
                select! {
                    _ = p_cancellation.cancelled() => {},
                    fd = tun_fd_callback(TunConfiguration { address, network_length, proxy_cidrs }) => {
                        let _ = tun_fd.send(fd).await;
                    }
                }
            });
        }

        p_address = address;
        p_proxy_cidrs = proxy_cidrs;
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

fn make_configuration_table(arguments: &[Argument]) -> Table {
    let mut table = Table::new();
    let mut flags = Table::new();
    let mut identity = Table::new();
    let mut listeners = Vec::<Value>::new();
    let mut peer = Vec::<Value>::new();
    let mut forwards = Vec::<Value>::new();
    let mut tcp_whitelist = Vec::<Value>::new();
    let mut udp_whitelist = Vec::<Value>::new();

    for argument in arguments {
        match argument {
            Argument::NoTun => {
                flags.insert("no_tun".into(), Value::Boolean(true));
            }
            Argument::Compression(name) => {
                flags.insert("data_compress_algo".into(), Value::Integer(match name.as_ref() {
                    "zstd" => 2,
                    _ => unimplemented!("unknown compression algorithm: {}", name),
                }));
            }
            Argument::MultiThread => {
                flags.insert("multi_thread".into(), Value::Boolean(true));
            }
            Argument::LatencyFirst => {
                flags.insert("latency_first".into(), Value::Boolean(true));
            }
            Argument::EnableKcpProxy => {
                flags.insert("enable_kcp_proxy".into(), Value::Boolean(true));
            }
            Argument::PublicServer(server) => {
                let mut public_server = Table::new();
                public_server.insert("uri".into(), Value::String(server.to_string()));
                peer.push(Value::Table(public_server));
            }
            Argument::NetworkName(name) => {
                identity.insert("network_name".into(), Value::String(name.to_string()));
            }
            Argument::NetworkSecret(secret) => {
                identity.insert("network_secret".into(), Value::String(secret.to_string()));
            }
            Argument::Listener { address, proto } => {
                listeners.push(Value::String(format!("{}://{}", proto.name(), address)));
            }
            Argument::PortForward(PortForward { local, remote, proto }) => {
                let mut forward = Table::new();
                forward.insert("bind_addr".into(), Value::String(local.to_string()));
                forward.insert("dst_addr".into(), Value::String(remote.to_string()));
                forward.insert("proto".into(), Value::String(proto.name().into()));
                forwards.push(Value::Table(forward));
            }
            Argument::DHCP => {
                table.insert("dhcp".into(), Value::Boolean(true));
            }
            Argument::HostName(name) => {
                table.insert("hostname".into(), Value::String(name.into()));
            }
            Argument::IPv4(address) => {
                table.insert("ipv4".into(), Value::String(address.to_string()));
            }
            Argument::TcpWhitelist(port) => {
                tcp_whitelist.push(Value::String(port.to_string()));
            }
            Argument::UdpWhitelist(port) => {
                udp_whitelist.push(Value::String(port.to_string()));
            }
            Argument::P2POnly => {
                flags.insert("p2p_only".into(), Value::Boolean(true));
            }
        }
    }

    table.insert("flags".into(), Value::Table(flags));
    table.insert("network_identity".into(), Value::Table(identity));
    table.insert("listeners".into(), Value::Array(listeners));
    table.insert("peer".into(), Value::Array(peer));
    table.insert("port_forward".into(), Value::Array(forwards));
    table.insert("tcp_whitelist".into(), Value::Array(tcp_whitelist));
    table.insert("udp_whitelist".into(), Value::Array(udp_whitelist));
    table
}

impl EasyTierInstance {
    fn runtime(&self) -> &Runtime {
        self.runtime.as_ref().expect("Runtime shouldn't be dropped before EasyTierInstance is dropped.")
    }
}

#[async_trait::async_trait]
impl EasyTier for EasyTierInstance {
    async fn stopped(&self) {
        let mut rx = self.event_receiver.resubscribe();

        loop {
            match rx.recv().await {
                Ok(_) | Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => return,
            }
        }
    }

    async fn get_players(&self) -> anyhow::Result<Vec<EasyTierMember>> {
        fn parse_address(address: Option<easytier::proto::common::Ipv4Inet>) -> Option<Ipv4Addr> {
            Some(Ipv4Addr::from_octets(address?.address?.addr.to_be_bytes()))
        }
        fn parse_stun_info(stun_info: Option<easytier::proto::common::StunInfo>) -> NatType {
            stun_info.map_or(NatType::Unknown, |stun| match stun.udp_nat_type() {
                easytier::proto::common::NatType::Unknown => NatType::Unknown,
                easytier::proto::common::NatType::OpenInternet => NatType::OpenInternet,
                easytier::proto::common::NatType::NoPat => NatType::NoPAT,
                easytier::proto::common::NatType::FullCone => NatType::FullCone,
                easytier::proto::common::NatType::Restricted => NatType::Restricted,
                easytier::proto::common::NatType::PortRestricted => NatType::PortRestricted,
                easytier::proto::common::NatType::Symmetric => NatType::Symmetric,
                easytier::proto::common::NatType::SymUdpFirewall => NatType::SymmetricUdpWall,
                easytier::proto::common::NatType::SymmetricEasyInc => NatType::SymmetricEasyIncrease,
                easytier::proto::common::NatType::SymmetricEasyDec => NatType::SymmetricEasyDecrease,
            })
        }

        let service = self.service.clone();
        self.runtime().spawn(async move {
            let neighbours = service.get_peer_manage_service()
                .list_route(BaseController::default(), ListRouteRequest::default())
                .await.context("cannot invoke list_route")?
                .routes;
            let myself = service.get_peer_manage_service()
                .show_node_info(BaseController::default(), ShowNodeInfoRequest::default())
                .await.context("cannot invoke show_node_info")?
                .node_info.context("failed to get node info")?;

            Ok(
                neighbours.into_iter()
                    .map(|route| EasyTierMember {
                        hostname: route.hostname,
                        address: parse_address(route.ipv4_addr),
                        nat: parse_stun_info(route.stun_info),
                        is_local: false,
                    })
                    .chain(once(EasyTierMember {
                        hostname: myself.hostname,
                        address: Ipv4Addr::from_str(&myself.ipv4_addr).ok(),
                        nat: parse_stun_info(myself.stun_info),
                        is_local: true,
                    }))
                    .collect::<Vec<_>>()
            )
        }).await?
    }

    async fn add_port_forward(&self, forwards: &[PortForward]) -> anyhow::Result<()> {
        let port_forwards = forwards.iter()
            .map(|forward| PortForwardPatch {
                action: ConfigPatchAction::Add as i32,
                cfg: Some(PortForwardConfigPb {
                    bind_addr: Some(forward.local.into()),
                    dst_addr: Some(forward.remote.into()),
                    socket_type: match forward.proto {
                        Proto::TCP => SocketType::Tcp,
                        Proto::UDP => SocketType::Udp,
                    } as i32,
                }),
            })
            .collect::<Vec<PortForwardPatch>>();

        let service = self.service.clone();
        self.runtime().spawn(async move {
            service.get_config_service()
                .patch_config(BaseController::default(), PatchConfigRequest {
                    patch: Some(InstanceConfigPatch { port_forwards, ..Default::default() }),
                    ..Default::default()
                })
                .await.context("cannot patch config")?;
            Ok(())
        }).await?
    }
}

impl Drop for EasyTierInstance {
    fn drop(&mut self) {
        self.runtime.take().expect("EasyTierInstance will be dropped once.").shutdown_background();
    }
}
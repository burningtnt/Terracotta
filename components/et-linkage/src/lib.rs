#![feature(async_fn_traits)]

use std::iter::once;
use easytier::common::config::TomlConfig;
use easytier::common::global_ctx::GlobalCtxEvent;
use easytier::instance::factory::{NativeCoreInstance, subscribe_native_instance_event};
use easytier::proto::api::config::{ConfigPatchAction, InstanceConfigPatch, PortForwardPatch};
use easytier::proto::common::{PortForwardConfigPb, SocketType};
use easytier::rpc_service::ApiRpcServer;
use std::mem::ManuallyDrop;
use std::net::Ipv4Addr;
use std::ops::Deref;
use std::pin::Pin;
use std::sync::Arc;
use easytier::instance::factory;
use terracotta::easytier::argument::{Argument, PortForward, Proto};
use terracotta::easytier::{EasyTier, EasyTierMember, NatType};
use terracotta::logging;
use tokio::runtime::Runtime;
use tokio::sync::broadcast::error::RecvError;
use toml::{Table, Value};

pub const VERSION: &str = env!("TERRACOTTA_ET_VERSION");

pub struct TunConfiguration {
    pub address: Ipv4Addr,
    pub network_length: u8,
    pub proxy_cidrs: Vec<String>,
}

pub type TunFd = Option<i32>;
pub type TunFdConfigurator = Arc<dyn Fn(TunConfiguration) -> Pin<Box<dyn Future<Output=TunFd> + Send>> + Send + Sync>;

struct EasyTierInstance {
    instance: Arc<NativeCoreInstance>,
    runtime: ETRuntime,
}

pub async fn invoke_easytier(
    arguments: &[Argument],
    tun_fd_callback: Option<TunFdConfigurator>,
) -> anyhow::Result<Box<dyn EasyTier>> {
    let configuration = toml::to_string(&Value::Table(make_configuration_table(arguments)))?;

    let runtime = ETRuntime::new(tokio::runtime::Builder::new_multi_thread()
        .thread_name("easytier-worker")
        .enable_all()
        .build()?);

    let manager = factory::native_instance_manager_with_runtime(runtime.handle().clone());
    let instance = manager.create(TomlConfig::new_from_str(&configuration)?, ())?;

    {
        let instance = instance.clone();
        runtime.spawn(async move {
            if let Err(e) = instance.start().await {
                logging!("EasyTier", "Instance crashed: {:?}", e);
            }
        });
    }

    #[cfg(debug_assertions)]
    {
        let server = ApiRpcServer::new(Some("tcp://127.0.0.1:15888".into()), None, Arc::new(manager))?
            .serve().await?;
        runtime.spawn(async move {
            std::future::pending::<()>().await;
            drop(server);
        });
    }

    if let Some(_) = tun_fd_callback {
        todo!("TunFD Binding for Android")
    }

    let mut events = subscribe_native_instance_event(&instance).expect("This is a native instance!");
    tokio::spawn(async move {
        loop {
            match events.recv().await {
                Ok(GlobalCtxEvent::PeerAdded(peer)) => logging!("EasyTier", "[{:08X}] new peer added", peer),
                Ok(GlobalCtxEvent::PeerRemoved(peer)) => logging!("EasyTier", "[{:08X}] new peer removed", peer),
                Ok(GlobalCtxEvent::PeerConnAdded(conn_info)) => logging!("EasyTier", "[{:08X}] new peer connection added", conn_info.peer_id),
                Ok(GlobalCtxEvent::PeerConnRemoved(conn_info)) => logging!("EasyTier", "[{:08X}] new peer connection lost", conn_info.peer_id),
                Ok(_) => {}
                Err(RecvError::Closed) => {
                    logging!("Easytier", "Instance closed peacefully");
                    return;
                }
                Err(RecvError::Lagged(_)) => {}
            }
        }
    });

    Ok(Box::new(EasyTierInstance { instance, runtime }))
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
    async fn execute<L, R>(&self, f: L) -> anyhow::Result<R>
    where
        L: AsyncFnOnce(Arc<NativeCoreInstance>) -> R + Send + 'static,
        L::CallOnceFuture: Future<Output=R> + Send + 'static,
        R: Send + 'static,
    {
        let instance = self.instance.clone();
        Ok(self.runtime.spawn(async move { f(instance).await }).await?)
    }
}

#[async_trait::async_trait]
impl EasyTier for EasyTierInstance {
    async fn stopped(&self) {
        let Some(mut rx) = subscribe_native_instance_event(&self.instance) else {
            return;
        };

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

        self.execute(async |instance|
            instance.route_snapshots().await
                .into_iter()
                .map(|route| EasyTierMember {
                    hostname: route.hostname,
                    address: parse_address(route.ipv4_addr),
                    nat: parse_stun_info(route.stun_info),
                    is_local: false,
                })
                .chain(
                    once(instance.node_snapshot().await)
                        .into_iter()
                        .map(|node| EasyTierMember {
                            hostname: node.hostname,
                            address: node.ipv4_addr.map(|addr| addr.address()),
                            nat: parse_stun_info(Some(node.stun_info)),
                            is_local: true,
                        })
                )
                .collect::<Vec<_>>()
        ).await
    }

    async fn add_port_forward(&self, forwards: &[PortForward]) -> anyhow::Result<()> {
        let patch = InstanceConfigPatch {
            port_forwards: forwards.iter()
                .map(|forward| PortForwardPatch {
                    action: ConfigPatchAction::Add as i32,
                    cfg: Some(PortForwardConfigPb::new(
                        match forward.proto {
                            Proto::TCP => SocketType::Tcp,
                            Proto::UDP => SocketType::Udp,
                        },
                        forward.local.into(),
                        Some(forward.remote.into()),
                        None,
                    )),
                })
                .collect::<Vec<_>>(),
            ..Default::default()
        };

        self.execute(async |instance| {
            easytier_core::management::apply_config_patch(&instance, patch, None).await
        }).await??;
        Ok(())
    }
}

#[repr(transparent)]
struct ETRuntime(ManuallyDrop<Runtime>);

impl ETRuntime {
    fn new(runtime: Runtime) -> Self {
        ETRuntime(ManuallyDrop::new(runtime))
    }
}

impl Deref for ETRuntime {
    type Target = Runtime;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Drop for ETRuntime {
    fn drop(&mut self) {
        unsafe { ManuallyDrop::take(&mut self.0) }.shutdown_background();
    }
}

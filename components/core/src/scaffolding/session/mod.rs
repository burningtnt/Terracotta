use crate::controller::Room;
use crate::easytier::argument::{Argument, Proto};
use std::net::{Ipv4Addr, SocketAddrV4};

pub mod client;
pub mod server;

fn default_arguments<T: IntoIterator<Item=String>>(room: &Room, public_servers: T) -> Vec<Argument> {
    let mut arguments: Vec<Argument> = Vec::with_capacity(32);

    for relay in [
        "https://etnode.zkitefly.eu.org/node1",
        "https://etnode.zkitefly.eu.org/node2",
    ] {
        arguments.push(Argument::PublicServer(relay.to_string()));
    }
    for relay in public_servers {
        arguments.push(Argument::PublicServer(relay));
    }
    arguments.extend_from_slice(&[
        Argument::NetworkName(room.network_name.clone()),
        Argument::NetworkSecret(room.network_secret.clone()),
        Argument::NoTun,
        Argument::Compression("zstd".to_string()),
        Argument::MultiThread,
        Argument::LatencyFirst,
        Argument::EnableKcpProxy,
        Argument::Listener {
            address: SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0).into(),
            proto: Proto::UDP,
        },
        Argument::Listener {
            address: SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0).into(),
            proto: Proto::TCP,
        },

        /* 写给未来的维护者，和想要开中转以帮助那些 NAT4 后面用户的开发者们：
           中国大陆地区 Minecraft 的玩家数量，和 NAT4 占比都超乎你的想象。
           因此，如果你真的开了这个，中转服务器绝对会被挤爆。
           请三思而后行。陶瓦联机强制开仅 p2p 模式是有原因的。

           For future maintainers, and those developers who want to
           enable forwarding traffics to boost the users behind NAT4,
           the players in Chinese mainland and the percentage of NAT4
           is much more tha your imagination. Therefore, if you allowed
           forwarding traffic, your server would gonna overload.
           Think twice before you act.
           */
        Argument::P2POnly
    ]);

    arguments
}

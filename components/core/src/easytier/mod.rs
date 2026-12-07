use crate::controller::ConnectionDifficulty;
use crate::easytier::argument::PortForward;
use std::cmp::PartialEq;
use std::net::Ipv4Addr;

pub mod argument;

#[derive(Debug)]
pub struct EasyTierMember {
    pub hostname: String,
    pub address: Option<Ipv4Addr>,
    pub is_local: bool,
    pub nat: NatType,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NatType {
    Unknown,
    OpenInternet,
    NoPAT,
    FullCone,
    Restricted,
    PortRestricted,
    Symmetric,
    SymmetricUdpWall,
    SymmetricEasyIncrease,
    SymmetricEasyDecrease,
}

pub fn calc_conn_difficulty(left: &NatType, right: &NatType) -> ConnectionDifficulty {
    let is = |types: &[NatType]| -> bool {
        types.contains(left) || types.contains(right)
    };

    if is(&[NatType::OpenInternet]) {
        ConnectionDifficulty::Easiest
    } else if is(&[NatType::NoPAT,NatType::FullCone]) {
        ConnectionDifficulty::Simple
    } else if is(&[NatType::Restricted, NatType::PortRestricted]) {
        ConnectionDifficulty::Medium
    } else {
        ConnectionDifficulty::Tough
    }
}

#[async_trait::async_trait]
pub trait EasyTier: Send + Sync {
    async fn stopped(&self);

    async fn get_players(&self) -> anyhow::Result<Vec<EasyTierMember>>;
    
    async fn add_port_forward(&self, forward: &[PortForward]) -> anyhow::Result<()>;
}
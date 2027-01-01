mod implementation;

use std::fmt::{Debug, Formatter};
pub use implementation::*;
use crate::controller::Room;
use crate::scaffolding::session::client::ClientSession;
use crate::scaffolding::session::server::HostSession;

pub enum AppState {
    Ide,

    Host {
        room: Room,
        session: HostSession,
    },

    Guest {
        room: Room,
        session: ClientSession,
    },
    Exception {
        kind: ExceptionType,
    },
}

#[derive(Debug)]
pub enum ExceptionType {
    EasyTierCrashed { is_host: bool },

    MinecraftServerClosed,

    ServerCannotLaunch,
    ConnectionCannotEstablish,
    ConnectionLost,

    ScaffoldingInternalException,
}

impl Debug for AppState {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            AppState::Ide => write!(f, "AppState::Waiting"),
            AppState::Host { room, session } => write!(f, "AppState::Host {{ room: {:?}, tier: {:?} }}", room, match session {
                HostSession::Tier0(_) => "tier0",
                HostSession::Tier1 => "tier1",
                HostSession::Tier2(_) => "tier2",
            }),
            AppState::Guest { room, session } => write!(f, "AppState::Guest {{ room: {:?}, tier: {:?} }}", room, match session {
                ClientSession::Tier0 => "tier0",
                ClientSession::Tier1(_) => "tier1",
                ClientSession::Tier2(_) => "tier2",
            }),
            AppState::Exception { kind } => {
                write!(f, "AppState::Exception {{ kind: {:?} }}", kind)
            }
        }
    }
}
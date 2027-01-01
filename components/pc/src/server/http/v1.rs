use crate::ApplicationSetup;
use core::str::FromStr;
use rocket::http::Status;
use rocket::serde::Deserialize;
use rocket::serde::json::Json;
use rocket::{Build, Rocket, State, get, post, routes};
use serde_json::Value;
use terracotta::controller::{AppState, ConnectionDifficulty, ExceptionType, Room};
use terracotta::scaffolding::session::client::ClientSession;
use terracotta::scaffolding::session::server::HostSession;
use crate::server::http::NonBrowser;

pub fn configure(rocket: Rocket<Build>) -> Rocket<Build> {
    rocket.mount("/api/v1", routes![state, join, host, reset, jvmti_fetch, jvmti_ok])
}

#[get("/")]
async fn state(_guard: NonBrowser) -> Json<Value> {
    let state = AppState::acquire().await;
    let revision = state.version();

    macro_rules! response {
        ($revision:expr, $state:literal) => {
            serde_json::json!({"revision": $revision, "state": $state})
        };
        ($revision:expr, $state:literal, $($rest:tt)*) => {
            serde_json::json!({
                "revision": $revision,
                "state": $state,
                $($rest)*
            })
        };
    }

    Json(match &*state {
        AppState::Ide => response!(revision, "ide"),

        AppState::Host { room, session: HostSession::Tier0(_) } => response!(revision, "tier0", "room": room.code),
        AppState::Host { room, session: HostSession::Tier1 } => response!(revision, "tier1", "room": room.code),
        AppState::Host { room, session: HostSession::Tier2(tier2) } => response!(
            revision, "tier2",
            "room": room.code,
            "profile_version": tier2.profile_version(),
            "host_profile": tier2.local_profile(),
            "guest_profiles": tier2.remote_profiles().map(|p| p.profile).collect::<Vec<_>>()
        ),
        AppState::Guest { room, session: ClientSession::Tier0 } => response!(revision, "guest-tier0", "room": room.code),
        AppState::Guest { room, session: ClientSession::Tier1(tier1) } => response!(
            revision, "guest-tier1",
            "room": room.code,
            "difficulty": match tier1.difficulty() {
                ConnectionDifficulty::Unknown => "unknown",
                ConnectionDifficulty::Easiest => "easiest",
                ConnectionDifficulty::Simple => "simple",
                ConnectionDifficulty::Medium => "medium",
                ConnectionDifficulty::Tough => "tough",
            }
        ),

        AppState::Guest { room, session: ClientSession::Tier2(tier2) } => response!(
            revision, "guest-tier2",
            "room": room.code,
            "server_address": if tier2.port() == 25565 { "127.0.0.1".into() } else { format!("127.0.0.1:{}", tier2.port()) },
            "profile_version": tier2.profile_version(),
            "local_profile": tier2.local_profile(),
            "host_profile": tier2.host_profile(),
            "guest_profiles": tier2.guest_profiles()
        ),

        AppState::Exception { kind } => response!(
            revision, "exception",
            "kind": match kind {
                ExceptionType::ConnectionCannotEstablish => "guest_conn_cannot_establis",
                ExceptionType::ConnectionLost => "guest_connection_lost",
                ExceptionType::EasyTierCrashed { .. } => "easytier_crashed",
                ExceptionType::ServerCannotLaunch => "host_server_cannot_launch",
                ExceptionType::MinecraftServerClosed => "minecraft_server_closed",
                ExceptionType::ScaffoldingInternalException => "scaffolding_internal_exception",
            }
        )
    })
}

#[derive(Deserialize)]
#[serde(crate = "rocket::serde")]
struct RoomSettings<'r> {
    room: Option<&'r str>,
    player_name: Option<&'r str>,
    public_nodes: Option<Vec<&'r str>>,
}

#[post("/commands/join", data = "<settings>")]
async fn join(_guard: NonBrowser, context: &State<ApplicationSetup>, settings: Json<RoomSettings<'_>>) -> Status {
    let (conflict, capture) = AppState::capture_with(
        |container| !matches!(&**container, AppState::Ide)
    ).await;
    if conflict { return Status::Conflict; }

    let Some(Ok(room)) = settings.room.map(Room::from_str) else { return Status::BadRequest };
    ClientSession::connect(
        capture,
        room,
        context.machine_id.to_string(),
        settings.player_name.unwrap_or("Anonymous Player").to_string(),
        context.vendor.to_string(),
        settings.public_nodes.as_deref()
            .map(|s| s.iter().map(|s| s.to_string()).collect::<Vec<_>>())
            .unwrap_or_default(),
    ).await;

    Status::Accepted
}

#[post("/commands/host", data = "<settings>")]
async fn host(_guard: NonBrowser, context: &State<ApplicationSetup>, settings: Json<RoomSettings<'_>>) -> Status {
    let (conflict, capture) = AppState::capture_with(
        |container| !matches!(&**container, AppState::Ide)
    ).await;
    if conflict { return Status::Conflict; }

    let Ok(room) = settings.room.map(Room::from_str).transpose() else { return Status::BadRequest };
    HostSession::begin(
        capture,
        room.unwrap_or_else(Room::random),
        context.machine_id.to_string(),
        settings.player_name.unwrap_or("Anonymous Player").to_string(), // TODO: I18N for Anonymous Player
        context.vendor.to_string(),
        settings.public_nodes.as_deref()
            .map(|s| s.iter().map(|s| s.to_string()).collect::<Vec<_>>())
            .unwrap_or_default(),
    ).await;

    Status::Accepted
}

#[post("/commands/reset")]
async fn reset(_guard: NonBrowser) -> Status {
    AppState::acquire().await.set(AppState::Ide);
    Status::NoContent
}

#[get("/jvmti")]
async fn jvmti_fetch(_guard: NonBrowser, context: &State<ApplicationSetup>) -> Vec<u8> {
    if let AppState::Guest { session: ClientSession::Tier2(tier2), .. } = &*AppState::acquire().await {
        let mut body = Vec::with_capacity(context.motd.len() + 2);
        body.extend_from_slice(context.motd.as_bytes());
        body.extend_from_slice(&tier2.port().to_be_bytes());
        return body;
    }
    Vec::new()
}

#[derive(Deserialize)]
#[serde(crate = "rocket::serde")]
struct JvmtiOkPayload {
    port: u16,
}

#[post("/jvmti", data = "<payload>")]
async fn jvmti_ok(_guard: NonBrowser, payload: Json<JvmtiOkPayload>) -> Status {
    let AppState::Host { session: HostSession::Tier0(tier0), .. } = &mut *AppState::acquire().await else {
        return Status::Conflict;
    };
    tier0.set_port(payload.port);
    Status::Ok
}

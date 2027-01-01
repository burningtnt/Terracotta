use crate::server::RuntimeContext;
use rocket::serde::json::Json;
use rocket::{get, http::Status, routes, Rocket, Build};
use serde_json::{Value, json};
use terracotta::controller::{AppState, ConnectionDifficulty, ExceptionType, Room};
use terracotta::scaffolding::profile::{Profile, ProfileKind, TypedProfile};
use terracotta::scaffolding::session::client::ClientSession;
use terracotta::scaffolding::session::server::HostSession;
use crate::server::http::NonBrowser;

fn legacy_profiles<'a>(local: &Profile, local_kind: &str, remotes: impl Iterator<Item=TypedProfile<&'a Profile>>) -> Vec<Value> {
    fn entry(profile: &Profile, kind: &str) -> Value {
        let mut value = json!(profile);
        value["kind"] = json!(kind);
        value
    }

    std::iter::once(entry(local, local_kind)).chain(remotes.map(|remote| {
        entry(remote.profile, match remote.kind {
            ProfileKind::Host => "Host",
            ProfileKind::Guest => "Guest",
        })
    })).collect()
}

#[get("/")]
async fn get_state(_guard: NonBrowser) -> Json<Value> {
    let state = AppState::acquire().await;
    let index = state.version();

    Json(match &*state {
        AppState::Ide => {
            json!({"state": "waiting", "index": index})
        }

        AppState::Host { session: HostSession::Tier0(_), .. } => {
            json!({"state": "host-scanning", "index": index})
        }
        AppState::Host { room, session: HostSession::Tier1 } => {
            json!({"state": "host-starting", "index": index, "room": room.code})
        }
        AppState::Host { room, session: HostSession::Tier2(tier2) } => {
            let profiles = legacy_profiles(tier2.local_profile(), "Host", tier2.remote_profiles());
            json!({"state": "host-ok", "index": index, "room": room.code, "profile_index": tier2.profile_version(), "profiles": profiles})
        }

        AppState::Guest { room, session: ClientSession::Tier0 } => {
            json!({"state": "guest-connecting", "index": index, "room": room.code})
        }

        AppState::Guest { room, session: ClientSession::Tier1(tier1) } => {
            json!({"state": "guest-starting", "index": index, "room": room.code, "difficulty": match tier1.difficulty() {
                ConnectionDifficulty::Unknown => "UNKNOWN",
                ConnectionDifficulty::Easiest => "EASIEST",
                ConnectionDifficulty::Simple => "SIMPLE",
                ConnectionDifficulty::Medium => "MEDIUM",
                ConnectionDifficulty::Tough => "TOUGH",
            }})
        }
        AppState::Guest { session: ClientSession::Tier2(tier2), .. } => {
            let url = if tier2.port() == 25565 { "127.0.0.1".into() } else { format!("127.0.0.1:{}", tier2.port()) };
            let profiles = legacy_profiles(tier2.local_profile(), "Local", tier2.remote_profiles());
            json!({"state": "guest-ok", "index": index, "url": url, "profile_index": tier2.profile_version(), "profiles": profiles})
        }

        AppState::Exception { kind, .. } => {
            let kind = match kind {
                ExceptionType::ConnectionCannotEstablish => 0,
                ExceptionType::ConnectionLost => 1,
                ExceptionType::EasyTierCrashed { is_host: false } => 2,
                ExceptionType::EasyTierCrashed { is_host: true } | ExceptionType::ServerCannotLaunch => 3,
                ExceptionType::MinecraftServerClosed => 4,
                ExceptionType::ScaffoldingInternalException => 5,
            };
            json!({"state": "exception", "index": index, "type": kind})
        }
    })
}

#[get("/ide")]
async fn set_state_ide(_guard: NonBrowser) -> Status {
    AppState::acquire().await.set(AppState::Ide);
    Status::Ok
}

#[get("/scanning?<room>&<player>&<public_nodes>")]
async fn set_state_scanning(_guard: NonBrowser, room: Option<String>, player: Option<String>, public_nodes: Vec<String>) -> Status {
    let room = match room {
        Some(room) => {
            let Ok(room) = room.parse::<Room>() else {
                return Status::BadRequest;
            };
            room
        }
        None => Room::random()
    };

    let runtime = RuntimeContext::get();
    HostSession::begin(AppState::capture().await, room, runtime.setup.machine_id.into(), player.unwrap_or_else(|| "Anonymous Player".into()), runtime.setup.vendor.into(), public_nodes).await;
    Status::Ok
}

#[get("/guesting?<room>&<player>&<public_nodes>")]
async fn set_state_guesting(_guard: NonBrowser, room: &str, player: Option<String>, public_nodes: Vec<String>) -> Status {
    let Ok(room) = room.parse::<Room>() else {
        return Status::BadRequest;
    };

    let runtime = RuntimeContext::get();
    ClientSession::connect(AppState::capture().await, room, runtime.setup.machine_id.into(), player.unwrap_or_else(|| "Anonymous Player".into()), runtime.setup.vendor.into(), public_nodes).await;
    Status::Ok
}


#[get("/log")]
fn download_log(_guard: NonBrowser) -> Status {
    Status::InternalServerError
}

#[get("/panic")]
fn panic(_guard: NonBrowser) {
    std::process::exit(0);
}

#[get("/meta")]
fn get_meta(_guard: NonBrowser) -> Json<Value> {
    Json(json!({
        "version": env!("TERRACOTTA_VERSION"),
        "compile_timestamp": macros::compile_time!().to_string(),
        "easytier_version": RuntimeContext::ET_VERSION,

        "target_tuple": format!(
            "{}-{}-{}-{}",
            env!("CARGO_CFG_TARGET_ARCH"),
            env!("CARGO_CFG_TARGET_VENDOR"),
            env!("CARGO_CFG_TARGET_OS"),
            env!("CARGO_CFG_TARGET_ENV"),
         ),
        "target_arch": env!("CARGO_CFG_TARGET_ARCH"),
        "target_vendor": env!("CARGO_CFG_TARGET_VENDOR"),
        "target_os": env!("CARGO_CFG_TARGET_OS"),
        "target_env": env!("CARGO_CFG_TARGET_ENV"),
    }))
}

#[get("/.well-known/appspecific/com.chrome.devtools.json")]
fn devtools(_guard: NonBrowser) -> Status {
    Status::NotFound
}

pub fn configure(rocket: Rocket<Build>) -> Rocket<Build> {
    rocket.mount(
        "/state",
        routes![
            get_state,
            set_state_ide,
            set_state_scanning,
            set_state_guesting,
            panic,
            download_log,
            get_meta,
            devtools,
        ],
    )
}

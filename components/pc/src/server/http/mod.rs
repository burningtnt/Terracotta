use crate::ApplicationSetup;
use crate::server::RuntimeContext;
use anyhow::Context;
use lock::PrimaryStateLarva;
use rocket::config::Ident;
use rocket::fairing::AdHoc;
use rocket::http::Status;
use rocket::log::LogLevel;
use rocket::request::{FromRequest, Outcome};
use rocket::{Build, Config, Request, Rocket, Shutdown};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::mpsc;
use tokio::sync::mpsc::Receiver;
use url::{Host, Url};

mod legacy;
mod v1;

enum Event {
    Started { port: u16, shutdown: Shutdown },
    Err(anyhow::Error),
    Shutdown,
}

pub fn server_main(lockfile: PrimaryStateLarva, mode: ApplicationSetup) -> anyhow::Result<()> {
    let rocket = Rocket::custom(Config {
        log_level: LogLevel::Critical,
        ident: Ident::try_new(format!("Terracotta/{} EasyTier/{}", env!("TERRACOTTA_VERSION"), RuntimeContext::ET_VERSION)).expect("SHOULD NOT BE HERE"),
        cli_colors: false,
        ..Default::default()
    });
    let rocket = legacy::configure(rocket);
    let rocket = v1::configure(rocket);
    let rocket = rocket.manage(mode);

    let runtime = Builder::new_multi_thread()
        .enable_all()
        .worker_threads(2)
        .build()?;
    let mut rocket = launch(&runtime, rocket);

    scopeguard::defer! { runtime.shutdown_background() }
    let mut shutdown = scopeguard::guard(None as Option<Shutdown>, |s| {
        if let Some(shutdown) = s {
            shutdown.notify();
        }
    });

    let mut lockfile = Some(lockfile);
    loop {
        match rocket.blocking_recv() {
            Some(Event::Started { port, shutdown: s }) => {
                shutdown.replace(s);
                lockfile.take().context("Cannot handle Event::Started twice.")?.mature(port)?;
                mode.set_port(port)?;
            }
            Some(Event::Err(err)) => return Err(err),
            Some(Event::Shutdown) | None => return Ok(()),
        }
    }
}

fn launch(runtime: &Runtime, rocket: Rocket<Build>) -> Receiver<Event> {
    let (sender, receiver) = mpsc::channel::<Event>(8);
    let liftoff = sender.clone();

    runtime.spawn(async move {
        let server = rocket
            .attach(AdHoc::on_liftoff("on_liftoff", move |rocket| Box::pin(async move {
                let _ = liftoff.send(Event::Started {
                    port: rocket.config().port,
                    shutdown: rocket.shutdown(),
                }).await;
            })))
            .launch();

        tokio::select! {
            server = server => {
                let _ = sender.send(match server {
                    Ok(_) => Event::Shutdown,
                    Err(e) => Event::Err(e.into())
                }).await;
            }
            _ = sender.closed() => {}
        }
    });

    receiver
}

struct NonBrowser;

#[rocket::async_trait]
impl<'r> FromRequest<'r> for NonBrowser {
    type Error = ();

    async fn from_request(request: &'r Request<'_>) -> Outcome<Self, Self::Error> {
        let Some(referrer) = request.headers().get_one("Referer") else { return Outcome::Success(NonBrowser) };
        let Ok(url) = Url::parse(referrer) else { return Outcome::Forward(Status::Unauthorized) };
        let is_local = match url.host() {
            Some(Host::Domain(domain)) => domain == "localhost",
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        };

        if is_local {
            Outcome::Success(NonBrowser)
        } else {
            Outcome::Forward(Status::Unauthorized)
        }
    }
}

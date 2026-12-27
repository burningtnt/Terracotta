use crate::controller::{AppState, AppStateCapture};
use crate::scaffolding::connect::server::Response;
use crate::scaffolding::profile::ProfileSnapshot;
use crate::scaffolding::session::server::HostSession;
use anyhow::Context;
use serde::Serializer as _;
use serde::ser::SerializeSeq;
use serde_json::{Serializer, Value};
use std::io;
use crate::logging;

macro_rules! rules {
    (
        ($namespace:expr, $path:expr) {
            $(
                $ns:ident:$p:ident
                $(
                    using
                        $($branches:ident: branches)?
                )?
                => $body:block,
            )*
            _ => $fallback:block
        }
    ) => {{
        const BRANCHES: &[(&str, &str)] = &[
            $((::core::stringify!($ns), ::core::stringify!($p)),)*
        ];

        match ($namespace, $path) {
            $(
                (::core::stringify!($ns), ::core::stringify!($p)) => {
                    $( $( let $branches = BRANCHES; )? )?
                    $body
                },
            )*
            _ => $fallback
        }
    }}
}

pub struct Handler {
    capture: AppStateCapture,
}

impl Handler {
    pub fn new(capture: AppStateCapture) -> Handler {
        Handler { capture }
    }

    pub async fn handle<'a>(&'a self, namespace: &'a str, path: &'a str, request: &'a [u8], response: &'a mut Response<'a>) -> anyhow::Result<u8> {
        let Handler { capture } = self;

        rules! { (namespace, path) {
            c:ping => {
                response.write(request);
            },
            c:protocols using protocols:branches => {
                for (i, (namespace, path)) in protocols.iter().enumerate() {
                    response.write(namespace.as_bytes());
                    response.write(b":");
                    response.write(path.as_bytes());
                    if i != protocols.len() - 1 {
                        response.write(b"\0");
                    }
                }
            },
            c:player_ping => {
                let value: Value = serde_json::from_str(&String::from_utf8_lossy(request))?;
                let object = value.as_object().ok_or(anyhow::anyhow!("value must be an object."))?;

                let name = object.get("name").and_then(|s| s.as_str()).context("name must be a string.")?;
                let machine_id = object.get("name").and_then(|s| s.as_str()).context("machine_id must be a string.")?;
                let vendor = object.get("name").and_then(|s| s.as_str()).context("vendor must be a string.")?;

                let mut capture = capture.try_capture().await;
                let Some(AppState::Host { session: HostSession::Tier2(tier2), ..}) = capture.as_deref_mut() else {
                    anyhow::bail!("The server is down!");
                };

                if tier2.profiles.update(ProfileSnapshot { machine_id, name, vendor })? {
                    logging!("ScaffoldingHost", "Player profile updated: {:?}", tier2.profiles.profiles().collect::<Vec<_>>());
                }
            },
            c:player_profiles_list => {
                let capture = capture.try_capture().await;
                let Some(AppState::Host { session: HostSession::Tier2(tier2), ..}) = capture.as_deref() else {
                    anyhow::bail!("The server is down!");
                };

                let mut serilizer = Serializer::new(response);
                let mut sequence = serilizer.serialize_seq(None)?;
                for profile in tier2.profiles.profiles() {
                    sequence.serialize_element(profile)?;
                }
                SerializeSeq::end(sequence)?;
            },
            _ => {
                response.write(b"Requested protocol hasn't been implemented.");
                return Ok(255)
            }
        }}

        Ok(0)
    }
}

impl<'a> io::Write for &'a mut Response<'a> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Response::write(self, buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
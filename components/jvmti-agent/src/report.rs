use std::borrow::Cow;
use crate::RUNTIME;
use anyhow::bail;
use lan_protocol::LanServer;
use lock::LockState;
use std::path::PathBuf;
use std::ptr;
use std::time::Duration;

pub fn try_fetch() -> anyhow::Result<Option<LanServer<'static>>> {
    let port = { RUNTIME.lock().port };
    if port == 0 {
        return Ok(None)
    }
    let mut body = ureq::post(&format!("http://localhost:{}/api/v1/jvmti/fetch", port))
        .send_empty()?
        .into_body()
        .read_to_vec()?;
    if body.len() <= 2 {
        bail!("body is too short");
    }

    let port = u16::from_be_bytes(body[body.len() - 2..].try_into()?);
    body.truncate(body.len() - 2);
    let motd = String::from_utf8(body)?;

    Ok(Some(LanServer::new(port, Cow::Owned(motd))))
}

pub fn try_report_ok(server: LanServer<'_>) -> anyhow::Result<()> {
    let port = { RUNTIME.lock().port };
    if port == 0 {
        bail!("not connected");
    }
    ureq::post(&format!("http://localhost:{}/api/v1/jvmti/ok", port)).send(format!("{{\"motd\": {}, \"port\": {}}}", server.motd(), server.port()))?;

    Ok(())
}

pub fn try_report_err(e: anyhow::Error) -> anyhow::Result<()> {
    println!("An exception occurred in terracotta jvmti agent: {:?}", e);

    let port = { RUNTIME.lock().port };
    if port == 0 {
        bail!("not connected");
    }
    ureq::post(&format!("http://localhost:{}/api/v1/jvmti/error?instance={:016X}", port, ptr::from_ref(&RUNTIME) as usize)).send(format!("{:?}", e))?;

    Ok(())
}

pub fn initialize_background(lock: PathBuf) {
    std::thread::spawn(move || {
        let Err(e) = run_background(lock);
        let _ = try_report_err(e);
    });
}

pub fn run_background(lock: PathBuf) -> anyhow::Result<!> {
    loop {
        std::thread::sleep(Duration::from_secs(10));
        let port = {
            let Ok(LockState::Secondary(state)) = LockState::new(&lock, None) else { continue; };
            state.port()
        };

        RUNTIME.lock().port = port;
    }
}
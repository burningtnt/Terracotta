use crate::controller::AppState;
use crate::logging;
use std::mem;
use std::ops::{Deref, DerefMut, DerefPure};
use std::panic::Location;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, SystemTime};
use tokio::sync::{Mutex, MutexGuard, Notify};

struct GlobalState {
    index: u32,
    fork: Arc<Notify>,
    value: AppState,
}

#[must_not_suspend = "Do not hold AppStateContainer across await!"]
#[clippy::has_significant_drop]
pub struct AppStateContainer {
    state: MutexGuard<'static, GlobalState>,
    should_fork: bool,
    measure: Option<(SystemTime, &'static Location<'static>)>,
}

#[derive(Clone)]
pub struct AppStateCapture {
    fork: Arc<Notify>,
}

impl AppState {
    #[track_caller]
    pub async fn acquire() -> AppStateContainer {
        static GLOBAL_STATE: LazyLock<Mutex<GlobalState>> = LazyLock::new(|| {
            Mutex::new(GlobalState { index: 1, fork: Arc::new(Notify::new()), value: AppState::Ide })
        });

        AppStateContainer {
            state: GLOBAL_STATE.lock().await,
            should_fork: true,
            measure: Some((SystemTime::now(), Location::caller())),
        }
    }

    #[track_caller]
    pub async fn capture_with<R, F>(f: F) -> (R, AppStateCapture)
    where
        F: Send + Sync + FnOnce(&mut AppStateContainer) -> R,
    {
        let mut container = Self::acquire().await;
        (f(&mut container), container.into_capture())
    }

    #[track_caller]
    pub async fn capture() -> AppStateCapture {
        Self::acquire().await.into_capture()
    }
}

impl ! Send for AppStateContainer {}
impl ! Sync for AppStateContainer {}

impl AppStateContainer {
    // TODO: Completely remove slow captures.
    // pub fn into_slow(mut self) -> AppStateContainer {
    //     self.measure = None;
    //     self
    // }

    pub fn set(mut self, state: AppState) -> AppStateCapture {
        self.state.value = state;
        self.increase()
    }

    pub fn replace<F>(mut self, f: F) -> AppStateCapture
    where
        F: FnOnce(AppState) -> AppState,
    {
        let legacy = mem::replace(&mut self.state.value, AppState::Ide);
        let _ = mem::replace(&mut self.state.value, f(legacy));

        self.increase()
    }

    pub fn update<F>(mut self, f: F) -> AppStateCapture
    where
        F: FnOnce(&mut AppState),
    {
        f(&mut self.state.value);

        self.increase()
    }

    pub fn update_result<F, R>(mut self, f: F) -> (R, AppStateCapture)
    where
        F: FnOnce(&mut AppState) -> R,
    {
        (
            f(&mut self.state.value),
            self.increase()
        )
    }

    pub fn increase(mut self) -> AppStateCapture {
        self.state.index += 1;
        if self.should_fork {
            self.state.fork.notify_waiters();
            self.state.fork = Arc::new(Notify::new());
        }

        logging!("State", "Switch to {:?}", &self.state.value);
        self.into_capture()
    }

    pub fn version(&self) -> u32 {
        self.state.index
    }

    pub fn into_capture(self) -> AppStateCapture {
        AppStateCapture { fork: self.state.fork.clone() }
    }
}

impl Drop for AppStateContainer {
    fn drop(&mut self) {
        if let Some((time, location)) = self.measure &&
            let Ok(d) = SystemTime::now().duration_since(time) &&
            d >= Duration::from_millis(150)
        {
            cfg_select! {
                debug_assertions => panic!("AppState has been locked for {}ms, at {}.", d.as_millis(), location),
                _ => logging!("State", "AppState has been locked for {}ms, at {}.", d.as_millis(), location),
            }
        }
    }
}

impl Deref for AppStateContainer {
    type Target = AppState;

    fn deref(&self) -> &Self::Target {
        &self.state.value
    }
}

impl DerefMut for AppStateContainer {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.state.value
    }
}

unsafe impl DerefPure for AppStateContainer {
}

impl AppStateCapture {
    #[track_caller]
    pub async fn try_capture(&self) -> Option<AppStateContainer> {
        self.validate_capture(AppState::acquire().await)
    }

    fn validate_capture(&self, mut container: AppStateContainer) -> Option<AppStateContainer> {
        if Arc::ptr_eq(&self.fork, &container.state.fork) {
            container.should_fork = false;
            Some(container)
        } else {
            None
        }
    }
    //
    // #[track_caller]
    // pub async fn try_capture_slow(&self) -> Option<AppStateContainer> {
    //     self.try_capture().await.map(|container| container.into_slow())
    // }

    pub fn cancel_token(&self) -> impl Future<Output=()> {
        self.fork.notified()
    }

    pub fn cancel_token_owned(&self) -> impl Future<Output=()> {
        self.fork.clone().notified_owned()
    }
}

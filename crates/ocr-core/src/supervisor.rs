//! Keeps the OCR engine alive between requests and stops it after a period of inactivity.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, TryLockError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use crate::engine::{Engine, EngineError};

/// What the supervisor needs from an engine; tests use a fake.
pub trait OcrBackend: Send {
    fn ocr_png(&mut self, png: &[u8]) -> Result<String, EngineError>;
    /// False once the backend can no longer answer (its process exited).
    fn is_running(&mut self) -> bool;
}

impl OcrBackend for Engine {
    fn ocr_png(&mut self, png: &[u8]) -> Result<String, EngineError> {
        Engine::ocr_png(self, png)
    }

    fn is_running(&mut self) -> bool {
        Engine::is_running(self)
    }
}

pub type BackendFactory = Box<dyn Fn() -> Result<Box<dyn OcrBackend>, EngineError> + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineState {
    Stopped,
    Loading,
    Ready,
    Busy,
}

impl EngineState {
    fn to_u8(self) -> u8 {
        self as u8
    }

    fn from_u8(v: u8) -> EngineState {
        match v {
            1 => EngineState::Loading,
            2 => EngineState::Ready,
            3 => EngineState::Busy,
            _ => EngineState::Stopped,
        }
    }
}

/// A change in the engine's life, for the app's log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineEvent {
    /// The engine is up; `restart` when it replaced one that had exited.
    Started {
        load: Duration,
        restart: bool,
    },
    StartFailed {
        error: String,
    },
    Stopped {
        reason: StopReason,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// The idle timeout elapsed.
    Idle,
    /// `stop` was called.
    Requested,
    /// The process ended by itself.
    Exited,
}

pub type EventSink = Arc<dyn Fn(EngineEvent) + Send + Sync>;

struct Inner {
    backend: Option<Box<dyn OcrBackend>>,
    last_used: Instant,
}

struct Shared {
    factory: BackendFactory,
    on_state: Arc<dyn Fn(EngineState) + Send + Sync>,
    events: OnceLock<EventSink>,
    /// Held for a whole request: this is what serialises requests. `on_state` runs under it, so a callback
    /// may call `state`, `set_idle_timeout` and `stop` but must not call `ocr_png`.
    inner: Mutex<Inner>,
    /// Apart from `inner`, so changing it never waits for a running request.
    idle: Mutex<Option<Duration>>,
    /// `stop` was asked while a request held `inner`; the request honours it when it ends.
    stop_pending: AtomicBool,
    state: AtomicU8,
    poll_ms: AtomicU64,
    watcher_started: AtomicBool,
}

/// Starts the backend on demand, serialises requests, restarts it once if it died and stops it when idle.
/// Cloning shares the same engine.
#[derive(Clone)]
pub struct Supervisor {
    shared: Arc<Shared>,
}

fn lock(m: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    fn set_state(&self, s: EngineState) {
        self.state.store(s.to_u8(), Ordering::SeqCst);
        (self.on_state)(s);
    }

    fn emit(&self, event: EngineEvent) {
        if let Some(sink) = self.events.get() {
            sink(event);
        }
    }

    /// Drop the backend (stopping it) and report `Stopped`.
    fn drop_backend(&self, inner: &mut Inner, reason: StopReason) {
        inner.backend = None;
        self.set_state(EngineState::Stopped);
        self.emit(EngineEvent::Stopped { reason });
    }

    /// Start a backend; `restart` when it replaces one that exited.
    fn start_backend(&self, inner: &mut Inner, restart: bool) -> Result<(), EngineError> {
        self.set_state(EngineState::Loading);
        let started = Instant::now();
        match (self.factory)() {
            Ok(b) => {
                inner.backend = Some(b);
                self.emit(EngineEvent::Started {
                    load: started.elapsed(),
                    restart,
                });
                Ok(())
            }
            Err(e) => {
                self.set_state(EngineState::Stopped);
                self.emit(EngineEvent::StartFailed { error: e.to_string() });
                Err(e)
            }
        }
    }

    /// Run one call on the live backend, reporting `Busy`.
    fn call(&self, inner: &mut Inner, png: &[u8]) -> Result<String, EngineError> {
        self.set_state(EngineState::Busy);
        inner
            .backend
            .as_mut()
            .expect("a backend is running when a call is made")
            .ocr_png(png)
    }
}

impl Supervisor {
    pub fn new(
        factory: BackendFactory,
        idle: Option<Duration>,
        on_state: Arc<dyn Fn(EngineState) + Send + Sync>,
    ) -> Supervisor {
        Supervisor {
            shared: Arc::new(Shared {
                factory,
                on_state,
                events: OnceLock::new(),
                inner: Mutex::new(Inner {
                    backend: None,
                    last_used: Instant::now(),
                }),
                idle: Mutex::new(idle),
                stop_pending: AtomicBool::new(false),
                state: AtomicU8::new(EngineState::Stopped.to_u8()),
                poll_ms: AtomicU64::new(1000),
                watcher_started: AtomicBool::new(false),
            }),
        }
    }

    /// Report lifecycle events to `sink`. Same rules as `on_state`: it runs under the request lock.
    /// Only the first sink set is kept.
    pub fn with_events(self, sink: EventSink) -> Supervisor {
        let _ = self.shared.events.set(sink);
        self
    }

    /// How often the idle watcher looks at the engine (default 1 s).
    pub fn with_poll_interval(self, every: Duration) -> Supervisor {
        self.shared
            .poll_ms
            .store(every.as_millis().max(1) as u64, Ordering::SeqCst);
        self
    }

    pub fn state(&self) -> EngineState {
        EngineState::from_u8(self.shared.state.load(Ordering::SeqCst))
    }

    pub fn set_idle_timeout(&self, idle: Option<Duration>) {
        *self.shared.idle.lock().unwrap_or_else(|e| e.into_inner()) = idle;
    }

    /// Stop the engine (it starts again on the next request). Immediate when no request is running;
    /// otherwise deferred to the end of the running request, or at worst to the next idle-watcher poll.
    ///
    /// `on_state` callbacks must not capture a strong `Supervisor` clone: it would form an `Arc` cycle
    /// and the engine would never be dropped. Capture a `Weak` or an app handle instead.
    pub fn stop(&self) {
        self.shared.stop_pending.store(true, Ordering::SeqCst);
        // Busy (or called from a state callback): the running request drops the backend when it ends.
        if let Ok(mut inner) = self.shared.inner.try_lock() {
            self.shared.stop_pending.store(false, Ordering::SeqCst);
            if inner.backend.is_some() {
                self.shared.drop_backend(&mut inner, StopReason::Requested);
            }
        }
    }

    /// OCR one PNG, starting the engine when needed. A request is retried once on a fresh engine
    /// when the engine died, whether before or during it.
    pub fn ocr_png(&self, png: &[u8]) -> Result<String, EngineError> {
        self.ensure_watcher();
        let shared = &self.shared;
        let mut inner = lock(&shared.inner);
        shared.stop_pending.store(false, Ordering::SeqCst);
        let mut exited = false;
        if let Some(b) = inner.backend.as_mut()
            && !b.is_running()
        {
            shared.drop_backend(&mut inner, StopReason::Exited);
            exited = true;
        }
        if inner.backend.is_none() {
            shared.start_backend(&mut inner, exited)?;
        }
        let mut result = shared.call(&mut inner, png);
        if result.is_err() && inner.backend.as_mut().is_some_and(|b| !b.is_running()) {
            shared.drop_backend(&mut inner, StopReason::Exited);
            shared.start_backend(&mut inner, true)?;
            result = shared.call(&mut inner, png);
        }
        if inner.backend.as_mut().is_some_and(|b| !b.is_running()) {
            shared.drop_backend(&mut inner, StopReason::Exited);
        } else {
            shared.set_state(EngineState::Ready);
            // After `Ready`, so a `stop` from the `Ready` callback or from another thread is not lost.
            if shared.stop_pending.swap(false, Ordering::SeqCst) {
                shared.drop_backend(&mut inner, StopReason::Requested);
            }
        }
        inner.last_used = Instant::now();
        result
    }

    /// Start the idle watcher once. It holds only a `Weak`, so it ends with the last `Supervisor`.
    fn ensure_watcher(&self) {
        if self.shared.watcher_started.swap(true, Ordering::SeqCst) {
            return;
        }
        let weak: Weak<Shared> = Arc::downgrade(&self.shared);
        thread::spawn(move || {
            loop {
                // Do not keep the supervisor alive while asleep.
                let Some(poll_ms) = weak.upgrade().map(|s| s.poll_ms.load(Ordering::SeqCst)) else {
                    return;
                };
                thread::sleep(Duration::from_millis(poll_ms));
                let Some(shared) = weak.upgrade() else { return };
                // A request in progress holds the lock: the engine is not idle then.
                let mut inner = match shared.inner.try_lock() {
                    Ok(g) => g,
                    Err(TryLockError::Poisoned(e)) => e.into_inner(),
                    Err(TryLockError::WouldBlock) => continue,
                };
                let idle = *shared.idle.lock().unwrap_or_else(|e| e.into_inner());
                let stop = shared.stop_pending.swap(false, Ordering::SeqCst);
                if inner.backend.is_some() {
                    if stop {
                        shared.drop_backend(&mut inner, StopReason::Requested);
                    } else if idle.is_some_and(|idle| inner.last_used.elapsed() >= idle) {
                        shared.drop_backend(&mut inner, StopReason::Idle);
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    use super::*;
    use crate::engine::EngineError;

    /// Counters shared by every fake backend a test creates.
    #[derive(Default)]
    struct Stats {
        starts: AtomicUsize,
        calls: AtomicUsize,
        drops: AtomicUsize,
        live: AtomicUsize,
        max_live: AtomicUsize,
        /// Set by the test to make the current backend die.
        kill_current: AtomicBool,
        /// Every call kills the backend and fails.
        die_on_call: AtomicBool,
        call_delay_ms: AtomicUsize,
    }

    struct Fake {
        stats: Arc<Stats>,
        alive: bool,
    }

    impl OcrBackend for Fake {
        fn ocr_png(&mut self, _png: &[u8]) -> Result<String, EngineError> {
            let now = self.stats.live.fetch_add(1, Ordering::SeqCst) + 1;
            self.stats.max_live.fetch_max(now, Ordering::SeqCst);
            self.stats.calls.fetch_add(1, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(
                self.stats.call_delay_ms.load(Ordering::SeqCst) as u64
            ));
            self.stats.live.fetch_sub(1, Ordering::SeqCst);
            if self.stats.die_on_call.load(Ordering::SeqCst) {
                self.alive = false;
                return Err(EngineError::Http("died".into()));
            }
            Ok("text".into())
        }

        fn is_running(&mut self) -> bool {
            if self.stats.kill_current.swap(false, Ordering::SeqCst) {
                self.alive = false;
            }
            self.alive
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            self.stats.drops.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn setup(idle: Option<Duration>) -> (Supervisor, Arc<Stats>, Arc<Mutex<Vec<EngineState>>>) {
        let stats = Arc::new(Stats::default());
        let states = Arc::new(Mutex::new(Vec::new()));
        let factory_stats = stats.clone();
        let factory: BackendFactory = Box::new(move || {
            factory_stats.starts.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(Fake {
                stats: factory_stats.clone(),
                alive: true,
            }))
        });
        let seen = states.clone();
        let sup = Supervisor::new(factory, idle, Arc::new(move |s| seen.lock().unwrap().push(s)))
            .with_poll_interval(Duration::from_millis(20));
        (sup, stats, states)
    }

    /// Like `setup`, recording the lifecycle events too.
    fn setup_with_events(idle: Option<Duration>) -> (Supervisor, Arc<Stats>, Arc<Mutex<Vec<EngineEvent>>>) {
        let (sup, stats, _) = setup(idle);
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = events.clone();
        let sup = sup.with_events(Arc::new(move |e| seen.lock().unwrap().push(e)));
        (sup, stats, events)
    }

    /// The events with load times zeroed, so they compare.
    fn kinds(events: &Mutex<Vec<EngineEvent>>) -> Vec<EngineEvent> {
        events
            .lock()
            .unwrap()
            .iter()
            .map(|e| match e {
                EngineEvent::Started { restart, .. } => EngineEvent::Started {
                    load: Duration::ZERO,
                    restart: *restart,
                },
                other => other.clone(),
            })
            .collect()
    }

    const STARTED: EngineEvent = EngineEvent::Started {
        load: Duration::ZERO,
        restart: false,
    };
    const RESTARTED: EngineEvent = EngineEvent::Started {
        load: Duration::ZERO,
        restart: true,
    };

    #[test]
    fn should_report_started_then_idle_stop_when_engine_goes_idle() {
        let (sup, _, events) = setup_with_events(Some(Duration::from_millis(100)));
        sup.ocr_png(b"x").unwrap();
        thread::sleep(Duration::from_millis(1000));
        assert_eq!(
            kinds(&events),
            vec![
                STARTED,
                EngineEvent::Stopped {
                    reason: StopReason::Idle
                }
            ]
        );
    }

    #[test]
    fn should_report_requested_stop_when_stop_is_called() {
        let (sup, _, events) = setup_with_events(None);
        sup.ocr_png(b"x").unwrap();
        sup.stop();
        sup.stop();
        assert_eq!(
            kinds(&events),
            vec![
                STARTED,
                EngineEvent::Stopped {
                    reason: StopReason::Requested
                }
            ]
        );
    }

    #[test]
    fn should_report_exit_and_restart_when_backend_died_between_requests() {
        let (sup, stats, events) = setup_with_events(None);
        sup.ocr_png(b"x").unwrap();
        stats.kill_current.store(true, Ordering::SeqCst);
        sup.ocr_png(b"x").unwrap();
        assert_eq!(
            kinds(&events),
            vec![
                STARTED,
                EngineEvent::Stopped {
                    reason: StopReason::Exited
                },
                RESTARTED
            ]
        );
    }

    #[test]
    fn should_report_start_failure_when_factory_fails() {
        let factory: BackendFactory = Box::new(|| Err(EngineError::Model("no model".into())));
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = events.clone();
        let sup = Supervisor::new(factory, None, Arc::new(|_| {}))
            .with_events(Arc::new(move |e| seen.lock().unwrap().push(e)));
        assert!(sup.ocr_png(b"x").is_err());
        assert_eq!(
            kinds(&events),
            vec![EngineEvent::StartFailed {
                error: "no model".into()
            }]
        );
    }

    #[test]
    fn should_measure_load_time_when_engine_starts() {
        let stats = Arc::new(Stats::default());
        let fs = stats.clone();
        let factory: BackendFactory = Box::new(move || {
            thread::sleep(Duration::from_millis(50));
            Ok(Box::new(Fake {
                stats: fs.clone(),
                alive: true,
            }))
        });
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = events.clone();
        let sup = Supervisor::new(factory, None, Arc::new(|_| {}))
            .with_events(Arc::new(move |e| seen.lock().unwrap().push(e)));
        sup.ocr_png(b"x").unwrap();
        let events = events.lock().unwrap();
        assert!(
            matches!(events[0], EngineEvent::Started { load, restart: false } if load >= Duration::from_millis(50)),
            "{events:?}"
        );
    }

    #[test]
    fn should_start_backend_on_first_request_when_stopped() {
        let (sup, stats, _) = setup(None);
        assert_eq!(sup.state(), EngineState::Stopped);
        assert_eq!(sup.ocr_png(b"x").unwrap(), "text");
        assert_eq!(stats.starts.load(Ordering::SeqCst), 1);
        assert_eq!(sup.state(), EngineState::Ready);
    }

    #[test]
    fn should_stop_backend_when_idle_timeout_elapses() {
        let (sup, stats, _) = setup(Some(Duration::from_millis(100)));
        sup.ocr_png(b"x").unwrap();
        thread::sleep(Duration::from_millis(1000));
        assert_eq!(sup.state(), EngineState::Stopped);
        assert_eq!(stats.drops.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn should_never_stop_when_idle_timeout_is_none() {
        let (sup, stats, _) = setup(None);
        sup.ocr_png(b"x").unwrap();
        thread::sleep(Duration::from_millis(400));
        assert_eq!(sup.state(), EngineState::Ready);
        assert_eq!(stats.drops.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn should_stop_backend_when_idle_timeout_is_set_later() {
        let (sup, stats, _) = setup(None);
        sup.ocr_png(b"x").unwrap();
        sup.set_idle_timeout(Some(Duration::from_millis(100)));
        thread::sleep(Duration::from_millis(1000));
        assert_eq!(sup.state(), EngineState::Stopped);
        assert_eq!(stats.drops.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn should_stop_backend_when_stop_is_called() {
        let (sup, stats, _) = setup(None);
        sup.ocr_png(b"x").unwrap();
        sup.stop();
        assert_eq!(sup.state(), EngineState::Stopped);
        assert_eq!(stats.drops.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn should_restart_transparently_when_backend_died_between_requests() {
        let (sup, stats, _) = setup(None);
        sup.ocr_png(b"x").unwrap();
        stats.kill_current.store(true, Ordering::SeqCst);
        assert_eq!(sup.ocr_png(b"x").unwrap(), "text");
        assert_eq!(stats.starts.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn should_retry_once_then_fail_when_backend_dies_during_request() {
        let (sup, stats, _) = setup(None);
        stats.die_on_call.store(true, Ordering::SeqCst);
        assert!(sup.ocr_png(b"x").is_err());
        assert_eq!(stats.starts.load(Ordering::SeqCst), 2);
        assert_eq!(sup.state(), EngineState::Stopped);
    }

    #[test]
    fn should_serialize_requests_when_called_from_two_threads() {
        let (sup, stats, _) = setup(None);
        stats.call_delay_ms.store(100, Ordering::SeqCst);
        let other = sup.clone();
        let t = thread::spawn(move || other.ocr_png(b"x").unwrap());
        sup.ocr_png(b"x").unwrap();
        t.join().unwrap();
        assert_eq!(stats.calls.load(Ordering::SeqCst), 2);
        assert_eq!(stats.max_live.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn should_report_loading_busy_ready_states_in_order() {
        let (sup, _, states) = setup(None);
        sup.ocr_png(b"x").unwrap();
        assert_eq!(
            *states.lock().unwrap(),
            vec![EngineState::Loading, EngineState::Busy, EngineState::Ready]
        );
    }

    #[test]
    fn should_drop_backend_and_stop_watcher_when_last_supervisor_dropped() {
        let (sup, stats, _) = setup(None);
        let sup = sup.with_poll_interval(Duration::from_secs(5));
        sup.ocr_png(b"x").unwrap();
        let weak = Arc::downgrade(&sup.shared);
        drop(sup);
        assert!(weak.upgrade().is_none(), "the watcher still holds the supervisor");
        assert_eq!(stats.drops.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn should_not_deadlock_when_state_callback_uses_the_supervisor() {
        let stats = Arc::new(Stats::default());
        let fs = stats.clone();
        let factory: BackendFactory = Box::new(move || {
            Ok(Box::new(Fake {
                stats: fs.clone(),
                alive: true,
            }))
        });
        let slot: Arc<Mutex<Option<Supervisor>>> = Arc::new(Mutex::new(None));
        let in_cb = slot.clone();
        let on_state: Arc<dyn Fn(EngineState) + Send + Sync> = Arc::new(move |_| {
            if let Some(sup) = in_cb.lock().unwrap().as_ref() {
                let _ = sup.state();
                sup.set_idle_timeout(Some(Duration::from_secs(60)));
                sup.stop();
            }
        });
        let sup = Supervisor::new(factory, None, on_state);
        *slot.lock().unwrap() = Some(sup.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = sup.clone();
        thread::spawn(move || tx.send(worker.ocr_png(b"x")).ok());
        let res = rx.recv_timeout(Duration::from_secs(5)).expect("deadlock in on_state");
        assert_eq!(res.unwrap(), "text");
        *slot.lock().unwrap() = None;
    }

    #[test]
    fn should_return_promptly_when_idle_timeout_is_set_during_a_request() {
        let (sup, stats, _) = setup(None);
        stats.call_delay_ms.store(1500, Ordering::SeqCst);
        let worker = sup.clone();
        let t = thread::spawn(move || worker.ocr_png(b"x").unwrap());
        thread::sleep(Duration::from_millis(300));
        let started = std::time::Instant::now();
        sup.set_idle_timeout(Some(Duration::from_secs(5)));
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "{:?}",
            started.elapsed()
        );
        t.join().unwrap();
    }

    #[test]
    fn should_stop_backend_when_state_callback_calls_stop_on_ready() {
        let stats = Arc::new(Stats::default());
        let fs = stats.clone();
        let factory: BackendFactory = Box::new(move || {
            Ok(Box::new(Fake {
                stats: fs.clone(),
                alive: true,
            }))
        });
        let slot: Arc<Mutex<Option<Supervisor>>> = Arc::new(Mutex::new(None));
        let in_cb = slot.clone();
        let on_state: Arc<dyn Fn(EngineState) + Send + Sync> = Arc::new(move |s| {
            if s == EngineState::Ready
                && let Some(sup) = in_cb.lock().unwrap().as_ref()
            {
                sup.stop();
            }
        });
        let sup = Supervisor::new(factory, None, on_state);
        *slot.lock().unwrap() = Some(sup.clone());
        sup.ocr_png(b"x").unwrap();
        assert_eq!(stats.drops.load(Ordering::SeqCst), 1);
        assert_eq!(sup.state(), EngineState::Stopped);
        *slot.lock().unwrap() = None;
    }
}

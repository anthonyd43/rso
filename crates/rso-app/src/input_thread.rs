//! The input thread. It creates the backend and keeps it, since DirectInput objects belong to
//! the thread that made them. About every 8 ms it polls, advances any assignment, turns the raw
//! readings into an `InputSample` and sends it to the UI.
//!
//! `Engine` is the logic with no threads and no Tauri in it, so it is tested directly. The
//! thread around it only paces the loop and carries events.

use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use rso_core::{
    resolve, step, Capture, CaptureOutcome, Control, ControlBindings, DeviceInfo, InputSample,
    RawSnapshot, CAPTURE_TIMEOUT,
};
use rso_input::{DirectInputBackend, InputBackend, SimulatedBackend};
use tauri::{AppHandle, Emitter, Manager};

use crate::config_store::ConfigStore;
use crate::controls::{BackendView, CaptureResult, ControlsState, DeviceView};

pub const INPUTS_EVENT: &str = "inputs";
pub const CONTROLS_EVENT: &str = "controls";
/// Set this environment variable to run on the scripted `SimulatedBackend` instead of DirectInput.
pub const SIMULATED_INPUT_VAR: &str = "RSO_SIMULATED_INPUT";

const POLL_EVERY: Duration = Duration::from_millis(8);
/// How often to look for controllers plugged in or removed.
const REFRESH_EVERY: Duration = Duration::from_secs(1);
/// Samples go to the UI in batches about this often, so about 60 events a second.
const SEND_EVERY: Duration = Duration::from_millis(16);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputCommand {
    StartCapture(Control),
    CancelCapture,
}

/// What one pass of the loop produced.
#[derive(Debug, Default)]
pub struct Tick {
    pub sample: Option<InputSample>,
    /// Present only when something the UI shows changed.
    pub controls: Option<ControlsState>,
}

pub struct Engine {
    backend: Option<Box<dyn InputBackend>>,
    devices: Vec<DeviceInfo>,
    capture: Capture,
    capture_since: Duration,
    last_capture: CaptureResult,
    store: Arc<ConfigStore>,
    bindings: ControlBindings,
    bindings_revision: u64,
    published: ControlsState,
}

impl Engine {
    /// `backend` is `Err` with the reason when it could not be opened. The engine then has no
    /// devices and says so, instead of failing.
    pub fn new(
        backend: Result<(Box<dyn InputBackend>, BackendView), String>,
        store: Arc<ConfigStore>,
    ) -> Engine {
        let (backend, view) = match backend {
            Ok((backend, view)) => (Some(backend), view),
            Err(detail) => (None, BackendView::Unavailable { detail }),
        };
        let devices = backend.as_ref().map(|b| b.devices()).unwrap_or_default();
        let bindings_revision = store.revision();
        let bindings = store.snapshot().bindings;
        let mut published = ControlsState::starting();
        published.backend = view;
        Engine {
            backend,
            devices,
            capture: Capture::Idle,
            capture_since: Duration::ZERO,
            last_capture: CaptureResult::None,
            store,
            bindings,
            bindings_revision,
            published,
        }
    }

    pub fn command(&mut self, command: InputCommand, now: Duration) {
        match command {
            InputCommand::StartCapture(control) => {
                self.capture = Capture::start(control);
                self.capture_since = now;
                self.last_capture = CaptureResult::None;
            }
            InputCommand::CancelCapture => {
                self.capture = Capture::Idle;
                self.last_capture = CaptureResult::None;
            }
        }
    }

    /// Looks for controllers plugged in or removed. Their effect shows on the next `tick`.
    pub fn refresh_devices(&mut self) {
        if let Some(backend) = self.backend.as_mut() {
            if backend.refresh() {
                self.devices = backend.devices();
            }
        }
    }

    /// `now` is the time since the thread started. Only differences between calls matter.
    pub fn tick(&mut self, now: Duration) -> Tick {
        let raw = match self.backend.as_mut() {
            Some(backend) => backend.poll(),
            None => RawSnapshot::default(),
        };
        self.advance_capture(&raw, now);
        self.reload_bindings();

        let sample = resolve(&self.bindings, &self.devices, &raw, now.as_micros() as u64);
        let controls = self.changed_controls(&raw);
        Tick {
            sample: Some(sample),
            controls,
        }
    }

    fn advance_capture(&mut self, raw: &RawSnapshot, now: Duration) {
        if self.capture.is_idle() {
            return;
        }
        if now.saturating_sub(self.capture_since) >= CAPTURE_TIMEOUT {
            if let Some(control) = self.capture.status().control() {
                self.last_capture = CaptureResult::TimedOut { control };
            }
            self.capture = Capture::Idle;
            return;
        }
        let capture = std::mem::replace(&mut self.capture, Capture::Idle);
        let (capture, outcome) = step(capture, &self.devices, raw);
        self.capture = capture;
        if let CaptureOutcome::Bound(assignment) = outcome {
            let control = assignment.control();
            let replaced = self
                .store
                .update(|config| config.bindings.assign(assignment));
            self.last_capture = CaptureResult::Bound { control, replaced };
        }
    }

    fn reload_bindings(&mut self) {
        let revision = self.store.revision();
        if revision != self.bindings_revision {
            self.bindings = self.store.snapshot().bindings;
            self.bindings_revision = revision;
        }
    }

    fn changed_controls(&mut self, raw: &RawSnapshot) -> Option<ControlsState> {
        let current = ControlsState {
            revision: self.published.revision,
            backend: self.published.backend.clone(),
            devices: self
                .devices
                .iter()
                .map(|d| DeviceView::new(d, raw))
                .collect(),
            bindings: self.bindings.clone(),
            capture: self.capture.status(),
            last_capture: self.last_capture.clone(),
            config: self.store.health(),
        };
        if current == self.published && self.published.revision > 0 {
            return None;
        }
        self.published = ControlsState {
            revision: self.published.revision + 1,
            ..current
        };
        Some(self.published.clone())
    }
}

/// How the UI side reaches the input thread.
pub struct InputHandle {
    commands: Sender<InputCommand>,
    controls: Arc<Mutex<ControlsState>>,
}

impl InputHandle {
    pub fn send(&self, command: InputCommand) -> Result<(), String> {
        self.commands
            .send(command)
            .map_err(|_| "the input thread has stopped".to_string())
    }

    pub fn controls(&self) -> ControlsState {
        lock(&self.controls).clone()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // The value is replaced whole, so a poisoned lock still holds a coherent one.
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// Starts the input thread. The backend is opened on that thread.
pub fn spawn(app: AppHandle, store: Arc<ConfigStore>) -> Result<InputHandle, String> {
    let (commands, inbox) = mpsc::channel();
    let controls = Arc::new(Mutex::new(ControlsState::starting()));
    let shared = Arc::clone(&controls);
    thread::Builder::new()
        .name("rso-input".to_string())
        .spawn(move || run(app, store, inbox, shared))
        .map_err(|e| format!("could not start the input thread: {e}"))?;
    Ok(InputHandle { commands, controls })
}

fn open_backend() -> Result<(Box<dyn InputBackend>, BackendView), String> {
    if std::env::var_os(SIMULATED_INPUT_VAR).is_some() {
        return Ok((Box::new(SimulatedBackend::new()), BackendView::Simulated));
    }
    DirectInputBackend::open()
        .map(|backend| {
            (
                Box::new(backend) as Box<dyn InputBackend>,
                BackendView::DirectInput,
            )
        })
        .map_err(|e| e.to_string())
}

fn run(
    app: AppHandle,
    store: Arc<ConfigStore>,
    inbox: Receiver<InputCommand>,
    shared: Arc<Mutex<ControlsState>>,
) {
    let mut engine = Engine::new(open_backend(), store);
    let started = Instant::now();
    let mut next_poll = started;
    let mut next_refresh = started + REFRESH_EVERY;
    let mut next_send = started;
    let mut batch: Vec<InputSample> = Vec::new();

    loop {
        let now = started.elapsed();
        loop {
            match inbox.try_recv() {
                Ok(command) => engine.command(command, now),
                Err(TryRecvError::Empty) => break,
                // The app dropped its handle: it is shutting down.
                Err(TryRecvError::Disconnected) => return,
            }
        }
        if Instant::now() >= next_refresh {
            engine.refresh_devices();
            next_refresh += REFRESH_EVERY;
        }

        let tick = engine.tick(now);
        if let Some(controls) = tick.controls {
            *lock(&shared) = controls.clone();
            let _ = app.emit(CONTROLS_EVENT, &controls);
        }
        batch.extend(tick.sample);
        // Half a poll of slack, so a send that is a hair early still goes out on this pass.
        if Instant::now() + POLL_EVERY / 2 >= next_send && !batch.is_empty() {
            let _ = app.emit(INPUTS_EVENT, &batch);
            batch.clear();
            next_send += SEND_EVERY;
            if next_send < Instant::now() {
                next_send = Instant::now();
            }
        }

        next_poll += POLL_EVERY;
        let behind = Instant::now().saturating_duration_since(next_poll);
        if behind > POLL_EVERY * 4 {
            next_poll = Instant::now();
        }
        thread::sleep(next_poll.saturating_duration_since(Instant::now()));
    }
}

#[tauri::command]
pub async fn start_axis_capture(control: Control, app: AppHandle) -> Result<(), String> {
    app.state::<InputHandle>()
        .send(InputCommand::StartCapture(control))
}

#[tauri::command]
pub async fn cancel_axis_capture(app: AppHandle) -> Result<(), String> {
    app.state::<InputHandle>().send(InputCommand::CancelCapture)
}

#[tauri::command]
pub async fn clear_binding(control: Control, app: AppHandle) {
    app.state::<Arc<ConfigStore>>()
        .update(|config| config.bindings.clear(control));
}

#[tauri::command]
pub async fn set_steering_range(degrees: u16, app: AppHandle) -> Result<(), String> {
    app.state::<Arc<ConfigStore>>()
        .update(|config| config.bindings.set_steering_range(degrees))
        .map_err(|e| e.to_string())
}

/// Read-only. The one command the stage window may call.
#[tauri::command]
pub async fn controls_state(app: AppHandle) -> ControlsState {
    app.state::<InputHandle>().controls()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config_store::test_support::Scratch;
    use rso_core::{Axis, AxisInfo, AxisValue, DeviceId, DeviceSnapshot, Reading, Unit};
    use std::collections::VecDeque;

    /// A backend that plays back prepared snapshots, then repeats the last one.
    struct Script {
        info: Vec<DeviceInfo>,
        snapshots: VecDeque<RawSnapshot>,
        last: RawSnapshot,
        refreshed_to: Option<Vec<DeviceInfo>>,
    }

    impl InputBackend for Script {
        fn devices(&self) -> Vec<DeviceInfo> {
            self.info.clone()
        }
        fn poll(&mut self) -> RawSnapshot {
            if let Some(next) = self.snapshots.pop_front() {
                self.last = next;
            }
            self.last.clone()
        }
        fn refresh(&mut self) -> bool {
            match self.refreshed_to.take() {
                Some(devices) => {
                    self.info = devices;
                    true
                }
                None => false,
            }
        }
    }

    fn wheel(id: &str) -> DeviceInfo {
        DeviceInfo {
            id: DeviceId::new(id.into()),
            name: "FANATEC Wheel".into(),
            axes: [Axis::X, Axis::Y]
                .into_iter()
                .map(|axis| AxisInfo {
                    axis,
                    name: axis.label().into(),
                    min: 0,
                    max: 65535,
                })
                .collect(),
        }
    }

    fn reading(id: &str, x: i32, y: i32) -> RawSnapshot {
        RawSnapshot {
            devices: vec![DeviceSnapshot {
                device: DeviceId::new(id.into()),
                reading: Reading::Live(vec![
                    AxisValue {
                        axis: Axis::X,
                        raw: x,
                    },
                    AxisValue {
                        axis: Axis::Y,
                        raw: y,
                    },
                ]),
            }],
        }
    }

    fn scratch_store(label: &str) -> (Arc<ConfigStore>, Scratch) {
        let dir = Scratch::new(label);
        (Arc::new(ConfigStore::open(&dir, |_| {})), dir)
    }

    fn engine(label: &str, snapshots: Vec<RawSnapshot>) -> (Engine, Arc<ConfigStore>, Scratch) {
        let (store, dir) = scratch_store(label);
        let script = Script {
            info: vec![wheel("A")],
            snapshots: snapshots.into(),
            last: RawSnapshot::default(),
            refreshed_to: None,
        };
        let backend: Box<dyn InputBackend> = Box::new(script);
        let engine = Engine::new(Ok((backend, BackendView::Simulated)), Arc::clone(&store));
        (engine, store, dir)
    }

    fn at(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    /// Ticks through `snapshots`, 8 ms apart, and returns the last tick.
    fn run_ticks(engine: &mut Engine, count: usize, start_ms: u64) -> Tick {
        let mut last = Tick::default();
        for i in 0..count {
            last = engine.tick(at(start_ms + 8 * i as u64));
        }
        last
    }

    #[test]
    fn the_first_tick_publishes_the_controls_and_an_unchanged_one_does_not() {
        let (mut engine, _store, _dir) = engine("first", vec![reading("A", 32767, 65535)]);
        let first = engine.tick(at(0));
        let state = first.controls.expect("the first tick publishes");
        assert_eq!(state.revision, 1);
        assert_eq!(state.devices.len(), 1);
        assert!(engine.tick(at(8)).controls.is_none());
    }

    #[test]
    fn an_unbound_control_has_no_value_in_the_sample() {
        let (mut engine, _store, _dir) = engine("unbound", vec![reading("A", 1, 2)]);
        let sample = engine.tick(at(0)).sample.unwrap();
        assert_eq!(sample.throttle, None);
        assert_eq!(sample.steering, None);
    }

    #[test]
    fn a_pedal_press_after_start_capture_binds_stores_and_starts_driving_the_sample() {
        // The first reading is consumed before Assign is pressed. The reading right after the
        // press is the baseline the capture compares against.
        let press = [
            reading("A", 32767, 65535),
            reading("A", 32767, 65535),
            reading("A", 32767, 40000),
            reading("A", 32767, 0),
            reading("A", 32767, 65535),
        ];
        let (mut engine, store, _dir) = engine("press", press.to_vec());
        engine.tick(at(0));
        engine.command(InputCommand::StartCapture(Control::Throttle), at(8));
        let mut states = Vec::new();
        let mut last_sample = None;
        for i in 1..5 {
            let tick = engine.tick(at(8 * i));
            states.extend(tick.controls);
            last_sample = tick.sample;
        }
        // The press was picked up at 40000 and finished when the pedal came back.
        let bound = store
            .snapshot()
            .bindings
            .throttle
            .expect("stored in the config");
        assert_eq!((bound.released, bound.pressed), (65535, 0));
        assert_eq!(
            states.last().unwrap().last_capture,
            CaptureResult::Bound {
                control: Control::Throttle,
                replaced: vec![]
            }
        );
        assert_eq!(
            states.last().unwrap().capture,
            rso_core::CaptureStatus::Idle
        );
        assert_eq!(last_sample.unwrap().throttle, Some(Unit::ZERO));
        assert!(states
            .iter()
            .any(|s| matches!(s.capture, rso_core::CaptureStatus::Tracking { .. })));
    }

    #[test]
    fn a_capture_that_nothing_answers_times_out_and_leaves_the_bindings_alone() {
        let (mut engine, store, _dir) = engine("timeout", vec![reading("A", 32767, 65535)]);
        engine.tick(at(0));
        engine.command(InputCommand::StartCapture(Control::Brake), at(0));
        let waiting = engine.tick(at(8)).controls.unwrap();
        assert_eq!(
            waiting.capture,
            rso_core::CaptureStatus::Waiting {
                control: Control::Brake
            }
        );
        let before = store.snapshot();
        assert!(engine.tick(at(14_900)).controls.is_none());
        let after = engine.tick(at(15_000)).controls.unwrap();
        assert_eq!(after.capture, rso_core::CaptureStatus::Idle);
        assert_eq!(
            after.last_capture,
            CaptureResult::TimedOut {
                control: Control::Brake
            }
        );
        assert_eq!(store.snapshot(), before);
    }

    #[test]
    fn cancel_returns_to_idle_without_touching_the_bindings() {
        let (mut engine, store, _dir) = engine("cancel", vec![reading("A", 32767, 65535)]);
        engine.tick(at(0));
        engine.command(InputCommand::StartCapture(Control::Clutch), at(8));
        engine.tick(at(8));
        engine.command(InputCommand::CancelCapture, at(16));
        let state = engine.tick(at(16)).controls.unwrap();
        assert_eq!(state.capture, rso_core::CaptureStatus::Idle);
        assert_eq!(state.last_capture, CaptureResult::None);
        assert_eq!(store.snapshot(), rso_core::Config::default());
    }

    #[test]
    fn starting_a_new_capture_clears_the_previous_result() {
        let (mut engine, _store, _dir) = engine("clears", vec![reading("A", 32767, 65535)]);
        engine.tick(at(0));
        engine.command(InputCommand::StartCapture(Control::Brake), at(0));
        engine.tick(at(15_000));
        engine.command(InputCommand::StartCapture(Control::Throttle), at(15_008));
        let state = engine.tick(at(15_008)).controls.unwrap();
        assert_eq!(state.last_capture, CaptureResult::None);
    }

    #[test]
    fn a_binding_changed_by_the_store_reaches_the_next_sample_and_the_controls() {
        let (mut engine, store, _dir) = engine("external", vec![reading("A", 32767, 65535)]);
        engine.tick(at(0));
        store.update(|c| c.bindings.steering_range_deg = 540);
        let state = engine.tick(at(8)).controls.unwrap();
        assert_eq!(state.bindings.steering_range_deg, 540);
        assert_eq!(state.revision, 2);
    }

    #[test]
    fn a_controller_plugged_in_later_appears_in_the_devices() {
        let (store, _dir) = scratch_store("hotplug");
        let script = Script {
            info: vec![],
            snapshots: VecDeque::new(),
            last: RawSnapshot::default(),
            refreshed_to: Some(vec![wheel("B")]),
        };
        let backend: Box<dyn InputBackend> = Box::new(script);
        let mut engine = Engine::new(Ok((backend, BackendView::DirectInput)), store);
        assert!(engine.tick(at(0)).controls.unwrap().devices.is_empty());
        engine.refresh_devices();
        let state = engine.tick(at(8)).controls.unwrap();
        assert_eq!(state.devices.len(), 1);
        assert_eq!(state.devices[0].id, "B");
    }

    #[test]
    fn a_backend_that_would_not_open_is_reported_and_the_engine_keeps_running() {
        let (store, _dir) = scratch_store("unavailable");
        let mut engine = Engine::new(Err("DirectInput8Create: nope".into()), store);
        engine.command(InputCommand::StartCapture(Control::Throttle), at(0));
        let tick = engine.tick(at(8));
        let state = tick.controls.unwrap();
        assert_eq!(
            state.backend,
            BackendView::Unavailable {
                detail: "DirectInput8Create: nope".into()
            }
        );
        assert!(state.devices.is_empty());
        assert_eq!(tick.sample.unwrap().throttle, None);
        engine.refresh_devices();
    }

    #[test]
    fn a_device_that_has_sent_nothing_is_reported_as_no_data() {
        let (mut engine, _store, _dir) = engine("nodata", vec![reading("A", 32767, 32767)]);
        let state = engine.tick(at(0)).controls.unwrap();
        assert_eq!(state.devices[0].data, crate::controls::DeviceData::NoData);
    }

    #[test]
    fn rebinding_an_axis_to_a_new_control_reports_the_control_it_replaced() {
        let (mut engine, store, _dir) = engine(
            "replace",
            vec![
                reading("A", 32767, 65535),
                reading("A", 32767, 65535),
                reading("A", 32767, 0),
                reading("A", 32767, 65535),
            ],
        );
        // Throttle already sits on Y.
        store.update(|c| {
            c.bindings.assign(rso_core::Assignment::Pedal(
                rso_core::Pedal::Throttle,
                rso_core::PedalBinding {
                    source: rso_core::AxisRef {
                        device: DeviceId::new("A".into()),
                        axis: Axis::Y,
                    },
                    released: 65535,
                    pressed: 0,
                },
            ));
        });
        engine.tick(at(0));
        engine.command(InputCommand::StartCapture(Control::Brake), at(8));
        run_ticks(&mut engine, 3, 8);
        let bindings = store.snapshot().bindings;
        assert!(bindings.throttle.is_none());
        assert!(bindings.brake.is_some());
    }
}

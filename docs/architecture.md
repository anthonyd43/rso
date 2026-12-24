# RSO architecture sketch

Status: accepted on 2026-12-02. The owner chose Shape B (Tauri, Rust, React) in section 3. Nothing is built yet.

Design source: Figma file "RSO (Racing Sim Overlays)", key `MK2eTWBVfA2tU1w6puv8yp`.

## 1. What we are building

RSO is a Windows app that draws overlays on top of a racing sim. The first game is Le Mans Ultimate (LMU). The first overlay is Input Telemetry.

Constraints from the owner:

- Windows only. LMU first, other sims later.
- Must not be flaggable as a cheat.
- Input Telemetry reads the wheel and pedals **locally from the devices**, not from game telemetry. (Owner decision, 2026-12-02.)
- Keep the app simple: game select, setup instructions, monitor setup, home with presets, preset wizard, on-screen edit mode.

## 2. Systems the app touches

| System | How RSO uses it | Confidence |
|---|---|---|
| Wheel and pedals (HID game controllers) | DirectInput, cooperative level `NONEXCLUSIVE \| BACKGROUND`, polled. The game keeps using the devices at the same time. | Documented by Microsoft. Not yet tested on the owner's Fanatec hardware (section 2.1). |
| `Windows.Gaming.Input` | Not used. It only delivers input to the focused app, and the game has focus. | Documented by Microsoft. |
| GameInput (GDK) | Not used. It can read in the background but adds a GDK dependency. | Documented. Kept as a fallback. |
| LMU built-in shared memory (`LMU_Data`) | Read-only, for gear, speed and "is the driver on track". Later for Relatives, Standings, Delta and Track Map. Needs `Settings → Gameplay → Enable Plugins` and a game restart. | Mapping name, setting and rates (100 Hz telemetry, 5 Hz scoring) come from three third-party projects. **The struct layout is not verified.** The one source read in detail (the `kerb` crate) uses the legacy rFactor 2 plugin mappings instead. |
| LMU REST API (`localhost:6397`) | Not needed for Input Telemetry. Other tools use it for standings details. | Third-party sources only. |
| Windows monitors | Enumerate displays with name, resolution, refresh rate and position. | Standard Win32. |
| Overlay window | A separate top-level window: transparent, always on top, not focusable, click-through while locked. LMU must run Borderless or Windowed. | Display-mode requirement documented by TinyPedal. |
| Easy Anti-Cheat | RSO never touches the game process. See section 8. | No official statement found on overlays. Existing tools use the same approach. |
| Config on disk | One JSON file under `%APPDATA%\RSO`. | Our own. |

### 2.1 The owner's hardware: Fanatec

The owner races on a Fanatec wheel and pedals. This does not change the DirectInput approach. With the Fanatec PC driver installed and the base in PC mode, the base is a normal Windows game controller, which is what DirectInput reads and what LMU itself uses.

What it does affect:

- **One device or two.** Pedals plugged into the wheel base (RJ12) show up as axes on the base. Pedals plugged in by USB show up as their own controller. Fanatec warns never to connect both at once. A binding stores device plus axis, so press-to-assign covers either setup.
- **Base mode.** The base must be in PC mode. Its compatibility mode presents a different device identity, so a binding made in one mode may not match in the other.
- **Steering angle in degrees.** DirectInput reports wheel position as a fraction of full rotation. The rotation range is the base's own setting, which DirectInput does not report. `steering_range_deg` is therefore entered by the user on the Controls screen. Reading it from LMU at unit 5 is a possible later convenience, not yet verified.
- **Force feedback.** The game drives force feedback. RSO only reads. It never sends effects and never changes a device setting (safety rule 4).

Not yet known and settled by the unit 1 probe: which axis numbers the owner's base and pedals use, and whether background reads work while LMU has the wheel acquired for force feedback.

## 3. Two shapes considered

### Shape A: one native process (C#, .NET, WPF)

Everything runs in one process and one language. Overlays are small transparent WPF windows drawn with SkiaSharp. Input is read through a DirectInput wrapper. HyperTrace, an existing LMU overlay, is built this way.

- For: no process or language boundary, so no messages to design and nothing to keep in sync. Lowest input-to-pixel latency. Only the .NET SDK to install.
- Against: the Figma design has to be rebuilt by hand in XAML. Every new overlay is hand-written drawing code. Table-style overlays (Relatives, Standings) are slow to build this way.

### Shape B: Rust core with web views (Tauri 2, React, TypeScript)

A Rust core owns devices, game data, config and windows. The UI is web: one app window for the screens and one transparent "stage" window that covers the main monitor and hosts every overlay.

- For: the Figma design maps directly to HTML and CSS. New overlays are web components. Relatives and Standings are tables, which the web does well. The stage window gives the edit-mode toolbar and snap guides from the design a surface to live on.
- Against: two languages and a message boundary between them. One extra frame of latency is likely. Heavier developer setup (Rust, MSVC build tools, Node). Transparent click-through web views have known quirks.

### Pick: Shape B (accepted by the owner, 2026-12-02)

Shape A is structurally simpler. Shape B is chosen because the product is a growing library of overlays built from a Figma design, and that is where B saves the most work.

B's cost is the boundary, so the boundary gets one rule that keeps state from splitting: **the Rust core owns all state. Web views render what they are sent and send back intents. They never persist anything.**

If the stage window measurably hurts game frame time (checked in milestone 2), the fallback is to shrink the stage to the overlays' bounding box while locked. If web view overlays prove unworkable, Shape A remains the alternative; `rso-core` below would be the only part reused in spirit.

## 4. Modules

```
rso/
  crates/
    rso-core/        Pure domain types and logic. No I/O, no Win32. Fully unit-testable.
    rso-input/       DirectInput backend: enumerate devices, poll raw axes.
    rso-lmu/         LMU shared-memory reader: link state, car state.
    rso-app/         Tauri binary: config store, window manager, command and event wiring.
  ui/
    app/             Screens: game select, setup, monitors, home, preset wizard.
    stage/           Overlay host: locked mode and edit mode.
    overlays/        One folder per overlay. input-telemetry/ first.
    design/          Tokens and shared components generated from the Figma file.
  docs/
  package.json, vite.config.ts, tsconfig.json    One npm package at the repo root; Vite's root is ui/.
```

As built in unit 0:

- `rso-lmu` does not exist yet. It arrives with unit 5.
- `ui/shared/` (added in unit 3) holds what both the app window and the stage use: the controls types and guards, and the live input hooks.
- The npm package sits at the repo root, not inside `ui/`, so `npm run app` works from the root and the Tauri CLI finds `crates/rso-app/tauri.conf.json` on its own.
- The app identifier is `app.rso.desktop`. Change it before the first public installer if a real domain exists by then; it decides where Windows stores the app's data.
- The app icon in `crates/rso-app/icons/` is a placeholder generated from `crates/rso-app/app-icon.png`, not from the Figma file.
- Barlow, Barlow Condensed and JetBrains Mono are not bundled yet, so the window falls back to Segoe UI and Consolas. Bundle them in unit 4.

Dependency direction: `rso-input` and `rso-lmu` depend on `rso-core`. `rso-app` depends on all three. Nothing depends on `rso-app`. The UI depends only on the generated command and event types.

## 5. Core types (`rso-core`)

```rust
/// 0.0..=1.0, clamped at construction.
pub struct Unit(f32);
/// -1.0 (full left) ..= 1.0 (full right), clamped at construction.
pub struct Steer(f32);

/// None means "no value": the control is unbound, its device is unavailable,
/// or the device has sent nothing yet.
pub struct InputSample {
    pub at_micros: u64,
    pub throttle: Option<Unit>,
    pub brake: Option<Unit>,
    pub clutch: Option<Unit>,
    pub steering: Option<Steer>,
}

pub struct DeviceId(String);            // DirectInput instance GUID
/// One of the eight axis slots DirectInput reports. An enum, so a bad axis number cannot exist.
pub enum Axis { X, Y, Z, Rx, Ry, Rz, Slider0, Slider1 }
pub struct AxisRef { pub device: DeviceId, pub axis: Axis }

// Raw readings, before bindings turn them into pedals and steering.
pub struct AxisInfo { pub axis: Axis, pub name: String, pub min: i32, pub max: i32 }
pub struct DeviceInfo { pub id: DeviceId, pub name: String, pub axes: Vec<AxisInfo> }
pub struct AxisValue { pub axis: Axis, pub raw: i32 }
/// A failed read is Unavailable, never zeros, so it cannot be mistaken for a released pedal.
pub enum Reading { Live(Vec<AxisValue>), Unavailable { detail: String } }
pub struct DeviceSnapshot { pub device: DeviceId, pub reading: Reading }
pub struct RawSnapshot { pub devices: Vec<DeviceSnapshot> }

/// What a device's reading means. The placeholder rule lives here and nowhere else:
/// every axis at the midpoint of its own range means the device has sent nothing yet.
pub enum Data<'a> { Missing, Unavailable(&'a str), NoData, Live(&'a [AxisValue]) }
pub fn data_for<'a>(device: &DeviceInfo, raw: &'a RawSnapshot) -> Data<'a>;

/// The two ends give the direction, so there is no invert flag. No deadzone yet.
pub struct PedalBinding { pub source: AxisRef, pub released: i32, pub pressed: i32 }
pub struct SteeringBinding { pub source: AxisRef, pub full_left: i32, pub full_right: i32 }
pub enum Control { Throttle, Brake, Clutch, Steering }
pub enum Pedal { Throttle, Brake, Clutch }
pub struct ControlBindings {
    pub throttle: Option<PedalBinding>,
    pub brake: Option<PedalBinding>,
    pub clutch: Option<PedalBinding>,
    pub steering: Option<SteeringBinding>,
    pub steering_range_deg: u16,          // lock to lock, 90..=3600, default 900
}
pub enum Assignment { Pedal(Pedal, PedalBinding), Steering(SteeringBinding) }

/// Press-to-assign, stepped once per snapshot. No clock: the caller times it out.
pub enum Capture {
    Idle,
    Waiting { control: Control, baseline: Option<RawSnapshot> },
    Tracking { pedal: Pedal, source: AxisRef, released: i32, extreme: i32 },
}
pub enum CaptureOutcome { Pending, Bound(Assignment) }

pub enum GameId { Lmu }
pub enum GameLink { NotRunning, WaitingForData, Connected { on_track: bool } }
pub enum Gear { Reverse, Neutral, Forward(u8) }
pub struct CarState { pub gear: Gear, pub speed_mps: f32 }

pub struct MonitorId(String);
pub struct Monitor {
    pub id: MonitorId,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
    pub is_windows_primary: bool,
}

pub enum OverlayKind { InputTelemetry }  // Relatives, Standings, Delta, TrackMap later
/// Position is the overlay's center as a fraction of the monitor, so a preset
/// survives a resolution change. The wizard shows pixels derived from it.
pub struct Placement { pub x: f32, pub y: f32, pub scale: f32, pub opacity: Unit }
pub struct OverlayInstance { pub kind: OverlayKind, pub placement: Placement }

pub struct PresetId(String);
pub struct Preset { pub id: PresetId, pub name: String, pub overlays: Vec<OverlayInstance> }

pub struct Config {
    pub version: u32,
    pub game: Option<GameId>,
    pub setup_dismissed: BTreeSet<GameId>,
    pub main_monitor: Option<MonitorId>,
    pub bindings: ControlBindings,
    pub presets: Vec<Preset>,
    pub active_preset: Option<PresetId>,
}
```

Key signatures:

```rust
// rso-core: pure
pub fn resolve(bindings: &ControlBindings, devices: &[DeviceInfo], raw: &RawSnapshot, at_micros: u64) -> InputSample;
pub fn step(capture: Capture, devices: &[DeviceInfo], raw: &RawSnapshot) -> (Capture, CaptureOutcome);

// rso-input
pub trait InputBackend {
    fn devices(&self) -> Vec<DeviceInfo>;
    fn poll(&mut self) -> RawSnapshot;
    fn refresh(&mut self) -> bool;       // re-enumerate; true when the set of devices changed
}

// rso-lmu
pub trait GameSource {
    fn link(&self) -> GameLink;
    fn car(&self) -> Option<CarState>;
}
```

`InputBackend` and `GameSource` each get a fake implementation, so the UI and overlays can be built and tested without a wheel or the game.

## 6. The boundary between core and UI

Intents (UI to core):

```
select_game(game)            dismiss_setup(game)
set_main_monitor(id)         identify_monitors()
start_axis_capture(control)  cancel_axis_capture()
clear_binding(control)       set_steering_range(degrees)
save_preset(preset)          delete_preset(id)        set_active_preset(id | null)
open_overlay(kind)           close_overlay(kind)
enter_edit_mode()            exit_edit_mode()         set_placement(kind, placement)
```

Streams (core to UI):

```
config    full Config snapshot, sent on every change
monitors  Monitor[], sent on change
controls  devices, bindings, capture state and config health, with a revision number, sent on change
inputs    InputSample[] batch, about 60 times a second
game      { link: GameLink, car: CarState | null }, on change
```

The TypeScript types for both lists are meant to be generated from the Rust types, so the two sides cannot drift. As of unit 3 they are still hand-written with type guards in `ui/shared/controls.ts`. Generate them in unit 4, when the list grows.

Each window may call only the commands its capability file names. The stage window may call one read-only query, `controls_state`, and listen to events. It can send no intent.

Two environment variables exist for testing. `RSO_SIMULATED_INPUT` swaps DirectInput for a scripted in-process device. `RSO_CONFIG_DIR` moves the config file, so a test never touches the real one.

## 7. Who owns what

| State | Owner | Everyone else |
|---|---|---|
| Selected game, dismissed setup, main monitor, bindings, presets, active preset | Config store in `rso-app`, persisted to one JSON file | Reads the `config` stream. Changes it only by sending an intent. |
| Live pedal and wheel values | Input thread in `rso-app`, using `rso-input` | Reads the `inputs` stream. |
| Game link and car state | `rso-lmu` reader | Reads the `game` stream. |
| Trace history shown in the overlay | The Input Telemetry overlay itself, a ring buffer of the last few seconds | Nobody. It is view state and is never saved. |
| Overlay position during a drag | The preset in the config store. The stage sends `set_placement` as the drag moves. | Wizard fields and the preview read it from `config`. |
| Stage window mode (locked or edit) | Window manager in `rso-app` | The stage reads its mode and draws handles and toolbar only in edit mode. |

## 8. Safety rules

These are invariants. `npm run check:safety` (`scripts/check-safety.mjs`) scans `crates/` and `ui/` and fails if a banned call is named in the code. There is no CI yet; run it before each commit and wire it into CI when CI exists.

1. Never open, read, write or inject into the game process. Banned: `OpenProcess`, `ReadProcessMemory`, `WriteProcessMemory`, `CreateRemoteThread`, DLL injection.
2. Never hook. Banned: `SetWindowsHookEx`, graphics API hooks, drawing inside the game's swap chain.
3. Never send input. Banned: `SendInput`, `keybd_event`, `mouse_event`, virtual controllers.
4. Devices are opened non-exclusive and read-only. RSO never sends force feedback and never changes a device setting.
5. Game data comes only from what the game publishes: its shared memory opened read-only, and its local REST API.
6. Overlays are drawn in RSO's own window.

Reading the devices locally strengthens this: Input Telemetry needs nothing from the game at all.

## 9. Build order

Each unit ends in something that can be checked before the next starts. The two riskiest facts are proven first.

| # | Unit | Done when |
|---|---|---|
| 0 | Toolchain and scaffold | A blank Tauri app starts from the repo. |
| 1 | Input probe | A console tool lists the wheel and pedals and prints live axis values **while LMU has focus**. |
| 2 | Stage probe | A static Input Telemetry overlay shows over Borderless LMU, clicks pass through to the game, and game frame time is measured with the stage on and off. |
| 3 | Bindings and live overlay | Press-to-assign works for throttle, brake, clutch and steering, and the overlay trace and bars follow the real pedals. |
| 4 | App shell | Config store plus the six designed screens work end to end: first launch, returning launch, presets, edit mode. |
| 5 | LMU link | `LMU_Data` layout is verified against the header on the owner's install. Gear and speed show. Overlays hide when the driver is not on track. |
| 6 | Packaging | Installer and start-with-Windows option. |

Unit 0 was done on 2026-12-02: `npm run app` opens the RSO window and the UI shows the version it read from the Rust core. Toolchain: Node.js 26.14, Rust 1.100.1 (MSVC), Visual Studio 2022 Build Tools 17.14 with the C++ workload, Tauri 2.13.

`rso-input` has the DirectInput backend, and the probe runs with:

```
cargo run -p rso-input --bin input-probe -- --seconds 60
```

It lists each controller with its axes, samples every 10 ms, and ends with a summary grouped by the title of the foreground window: samples, failed reads, and the lowest and highest value of each axis.
**Unit 1 was done on 2026-12-02.** Results on the owner's Fanatec base:

| Run | Foreground window | Samples | Failed reads | Axes |
|---|---|---|---|---|
| No game running | Claude | 4,000 | 0 | Wheel, accelerator, brake, clutch all moved over 0..65535 |
| LMU running and focused | Le Mans Ultimate v1.4200 | 5,996 | 0 | Same axes, all moved over 0..65535 |

Both ran at 100 samples per second. So background reads work while LMU has focus and holds the wheel. This was the riskiest fact behind the local-input decision.

What the runs showed:

- The base appears as two controllers, both named "FANATEC Wheel". Only the first one moves. Its id ends `-8001-444553540000`; the second ends `-8002-...` and never changed. Tell them apart by id, never by name.
- Axes on the live controller, all with range 0..65535, by the names the driver gives them: X is the wheel, Y is the accelerator, Rz is the brake, Slider1 is "Clutch", Slider0 is "Combined Pedals". Rx and Ry never moved. The names are not reliable: in unit 3 the clutch pedal turned out to move Slider0, not Slider1 (see below).
- The pedals are plugged into the base, so they are axes on the wheel's controller, not a separate device.
- Every axis reads 32767, the midpoint, until the base sends its first report, and it sends none while nothing moves. A two-second hands-off run read 32767 on every axis. Unit 3 must treat a controller as "no data yet" until a reading differs from that, or the overlay would show half throttle and half brake at startup.
- Released pedals read 65535 and pressed ones 0. Unit 1 inferred this; the bindings captured in unit 3 confirmed it. Press-to-assign learns the direction, so either works.

What unit 1 settled or added to the design:

- The backend owns a hidden top-level window, because DirectInput needs one for its cooperative level. It answers that window's messages on every `poll`, so the thread that owns the backend must keep polling.
- The backend holds COM pointers and a window tied to its thread. Create it and poll it on one thread.
- It reads each axis's range from the device and never sets one. Calibration lives in the bindings.
- Since unit 3 the backend re-enumerates on `refresh`, which the input thread calls every second. Seen working on the base on 2026-12-24: RSO started with the base off and listed no controllers, and both appeared once the base was powered on, with no restart.
- Not yet run against hardware: the reacquire path after the device is lost.

**Unit 2 was done on 2026-12-03.** The RSO window has a "Stage probe" button that creates or destroys the stage, and `scripts/check-stage.ps1` checks the live window.

- Window checks, scripted, on the owner's 5120x1440 primary monitor: the stage covered the monitor exactly, carried the transparent, topmost, no-activate and layered styles, and was never the foreground window across four on/off cycles.
- Over LMU in Borderless mode, reported by the owner: the overlay was visible, clicks reached the game including behind the overlay, and the frame rate was the same with the stage on and off. The frame rate was read from the screen, not logged, so no numbers are recorded. The fallback of shrinking the stage to the overlays' bounding box is not needed so far.

What unit 2 settled or added to the design:

- **The stage must be created visible.** The window library shows a window without activating it only while creating it. Creating it hidden and calling `show()` later made the stage the foreground window, which would take keyboard focus from the game. So the stage is built visible at the monitor's position and size, and hiding it means destroying it.
- "Stage off" is no window at all, not a hidden one.
- Commands are allowed per window. `build.rs` lists every command, and each window's capability file names the ones it may call. The stage's capability names none, and a call from the stage page is refused.
- Closing the main window exits the app. The stage has no taskbar button and takes no clicks, so it could not be closed by hand.
- The Input Telemetry overlay in `ui/overlays/input-telemetry/` was a static approximation in unit 2. Unit 3 made it live. Its styling is still not matched to the Figma file.

Unit 3 is built and passes on simulated input. On 2026-12-03 a script drove the real app through its UI on the simulated device: it assigned all four controls with the Assign buttons, watched each overlay value move through its range while the others stayed put, cleared one binding and saw "--", and found the bindings restored from disk after a restart.

**Unit 3 ran on the Fanatec base on 2026-12-24.** The owner assigned all four controls with the Assign buttons, and the running app and its `config.json` were read afterwards:

- All four bound to the live controller, the one whose id ends `-8001-444553540000`. The second controller stayed at "no data".
- Throttle is Y, brake is Rz, steering is X. Each pedal saved `released: 65535, pressed: 0`; steering saved `fullLeft: 0, fullRight: 65535`.
- **Clutch bound to Slider0, which the driver names "Combined Pedals", not to Slider1, which it names "Clutch".** Press-to-assign picks the axis that moved, so this is what the pedal press moved. The owner then pressed only the throttle and the Clutch row stayed at 0%, so Slider0 is not a mix of the other pedals on this base. Never bind by axis name.
- The bindings survived a restart on the default config path: RSO was closed and started again, and it loaded the same four from disk with no save error.
- The Controls panel showed both controllers with the same shortened id, because it kept only the last group. It now keeps the last two (`…8001-444553540000`).

Still open: the owner's own view of the overlay following the pedals with the stage on, and frame rate in LMU with the overlay live.

What unit 3 settled or added to the design:

- **Who owns what.** The config store in `rso-app` is the single owner of `Config`, currently `{ version, bindings }`, saved through a temp file and a rename. The input thread owns the backend and the capture state. Capture intents reach the thread by channel. `clear_binding` and `set_steering_range` go straight to the store, and the thread notices through the store's revision number.
- **Input thread pace.** It polls every 8 ms, about 125 samples a second, and sends about 60 batches a second.
- **Assignment baseline.** The baseline is each device's first real reading after Assign is clicked, never the placeholder. So a pedal already held down when Assign is clicked gives a wrong baseline.
- **Thresholds.** A pedal axis is picked after a quarter of its range. The wheel is picked after 5%, because its axis spans the whole rotation.
- **One axis, one control.** Assigning an axis that another control uses clears the other control, and the UI says so.
- **Bad config files** are kept as `config.json.bad-<seconds>` and RSO starts with defaults.
- **Simulated device.** One second of placeholder readings, then a 20-second cycle of five 4-second segments. Each is quiet for 2 seconds, then moves one axis: throttle, brake, clutch, wheel left, wheel right.
- **Known limit.** A device whose axes all truly sit at their midpoints reads as "no data" until something moves.
- **Design gap still open.** The Controls panel is provisional. It has no Figma screen yet.

Until unit 5, overlays show whenever a preset is active, and gear and speed are hidden.

## 10. Open items

Decisions for the owner:

- Whether gear and speed stay in Input Telemetry. They are the only parts that need the game.

Not yet verified:

- DirectInput background reads on the owner's Fanatec wheel and pedals, including while LMU holds the wheel for force feedback (unit 1).
- `LMU_Data` struct layout and where the official header ships (unit 5).
- Cost of a full-monitor transparent window over Borderless LMU (unit 2).
- Whether Easy Anti-Cheat has any published stance on external overlays.

Design gaps this plan creates:

- A **Controls** screen for assigning and calibrating pedals and wheel. It does not exist in the Figma file.
- Monitor setup needs a Home-launched variant without the onboarding stepper.
- The LMU setup screen should say that Input Telemetry works without it, and that the setting is for gear, speed and future overlays.
- Home's line "Overlays appear automatically when you are in the car" only becomes true at unit 5.

## 11. Sources

- LMU Pitwall: https://github.com/Swizzjack/lmu-pitwall
- TinyPedal: https://github.com/TinyPedal/TinyPedal
- HyperTrace: https://github.com/PoKPoK68/hypertrace
- kerb crate (legacy rF2 mappings): https://docs.rs/crate/kerb/0.1.1/source/src/lmu/connection.rs
- DirectInput cooperative levels: https://learn.microsoft.com/en-us/previous-versions/windows/desktop/ee417921(v=vs.85)
- RawGameController (focus requirement): https://learn.microsoft.com/en-us/uwp/api/windows.gaming.input.rawgamecontroller
- GameInput focus policy: https://learn.microsoft.com/en-in/gaming/gdk/docs/reference/input/gameinput-v0/enums/gameinputfocuspolicy-v0
- Fanatec, pedals not detected by the wheel base: https://help.fanatec.com/hc/en-us/articles/30485987692689-Self-Help-Pedals-are-not-detected-by-the-wheel-base
- Fanatec quick start guide (PC driver and PC mode): https://www.fanatec.com/ww/en/explorer/products/racing-wheels-wheel-bases/gran-turismo-dd-pro/
- Tauri overlay experience report: https://dev.to/manasightgg/why-i-chose-tauri-v2-for-a-desktop-overlay-in-2026-597h

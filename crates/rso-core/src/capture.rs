//! Press-to-assign. A state machine stepped once per snapshot, with no clock and no I/O.
//!
//! The user is asked to move one control. The axis that moves furthest from where it rested
//! is the one that gets bound. A pedal is then tracked until it comes back to rest, so the
//! binding records both ends of its travel and learns which way the pedal reads.

use std::time::Duration;

use serde::Serialize;

use crate::bindings::{Assignment, AxisRef, Control, Pedal, PedalBinding, SteeringBinding};
use crate::input::{data_for, Data, DeviceInfo, DeviceSnapshot, RawSnapshot, Reading};

/// A pedal axis counts as moved once it has travelled this fraction of its own range from rest.
pub const PICK_THRESHOLD: f64 = 0.25;
/// The same for the wheel, and much smaller: a wheel's axis spans its whole rotation, so a
/// quarter of it would be 225 degrees of turn on a 900 degree base, and more on a wider one.
pub const STEERING_PICK_THRESHOLD: f64 = 0.05;
/// A tracked pedal counts as released once it is within this fraction of its range of rest.
pub const RETURN_TOLERANCE: f64 = 0.10;
/// The caller gives up on a capture after this long. Core has no clock, so the caller measures it.
pub const CAPTURE_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Capture {
    Idle,
    /// Waiting for one axis to move away from where it rested. `baseline` holds, for each device,
    /// the first reading that was real data. A device that sends nothing is not in it.
    Waiting {
        control: Control,
        baseline: Option<RawSnapshot>,
    },
    /// A pedal axis was picked. Track how far it travels until it comes back to rest.
    Tracking {
        pedal: Pedal,
        source: AxisRef,
        released: i32,
        extreme: i32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureOutcome {
    Pending,
    Bound(Assignment),
}

/// What the UI is shown of a capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CaptureStatus {
    Idle,
    /// Nothing has moved far enough yet.
    Waiting {
        control: Control,
    },
    /// A pedal was picked and is being tracked back to rest.
    Tracking {
        control: Control,
    },
}

impl CaptureStatus {
    pub fn control(&self) -> Option<Control> {
        match self {
            CaptureStatus::Idle => None,
            CaptureStatus::Waiting { control } | CaptureStatus::Tracking { control } => {
                Some(*control)
            }
        }
    }
}

impl Capture {
    pub fn start(control: Control) -> Capture {
        Capture::Waiting {
            control,
            baseline: None,
        }
    }

    pub fn is_idle(&self) -> bool {
        matches!(self, Capture::Idle)
    }

    pub fn status(&self) -> CaptureStatus {
        match self {
            Capture::Idle => CaptureStatus::Idle,
            Capture::Waiting { control, .. } => CaptureStatus::Waiting { control: *control },
            Capture::Tracking { pedal, .. } => CaptureStatus::Tracking {
                control: pedal.control(),
            },
        }
    }
}

pub fn step(
    capture: Capture,
    devices: &[DeviceInfo],
    raw: &RawSnapshot,
) -> (Capture, CaptureOutcome) {
    match capture {
        Capture::Idle => (Capture::Idle, CaptureOutcome::Pending),
        Capture::Waiting { control, baseline } => {
            step_waiting(control, baseline.unwrap_or_default(), devices, raw)
        }
        Capture::Tracking {
            pedal,
            source,
            released,
            extreme,
        } => step_tracking(pedal, source, released, extreme, devices, raw),
    }
}

fn step_waiting(
    control: Control,
    mut baseline: RawSnapshot,
    devices: &[DeviceInfo],
    raw: &RawSnapshot,
) -> (Capture, CaptureOutcome) {
    remember_first_real_readings(&mut baseline, devices, raw);

    let pedal = pedal_of(control);
    let threshold = if pedal.is_some() {
        PICK_THRESHOLD
    } else {
        STEERING_PICK_THRESHOLD
    };
    let Some(moved) = furthest_moved(&baseline, devices, raw, threshold) else {
        let waiting = Capture::Waiting {
            control,
            baseline: Some(baseline),
        };
        return (waiting, CaptureOutcome::Pending);
    };

    let assignment = match pedal {
        Some(pedal) => {
            let tracking = Capture::Tracking {
                pedal,
                source: moved.source,
                released: moved.rest,
                extreme: moved.now,
            };
            return (tracking, CaptureOutcome::Pending);
        }
        None => steering_assignment(moved),
    };
    (Capture::Idle, CaptureOutcome::Bound(assignment))
}

fn pedal_of(control: Control) -> Option<Pedal> {
    match control {
        Control::Throttle => Some(Pedal::Throttle),
        Control::Brake => Some(Pedal::Brake),
        Control::Clutch => Some(Pedal::Clutch),
        Control::Steering => None,
    }
}

/// The wheel turned left by moving this way, so the end it moved toward is full left.
fn steering_assignment(moved: Moved) -> Assignment {
    let (low, high) = (moved.range.0, moved.range.1);
    let (full_left, full_right) = if moved.now > moved.rest {
        (high, low)
    } else {
        (low, high)
    };
    Assignment::Steering(SteeringBinding {
        source: moved.source,
        full_left,
        full_right,
    })
}

fn step_tracking(
    pedal: Pedal,
    source: AxisRef,
    released: i32,
    extreme: i32,
    devices: &[DeviceInfo],
    raw: &RawSnapshot,
) -> (Capture, CaptureOutcome) {
    let still = |extreme| Capture::Tracking {
        pedal,
        source: source.clone(),
        released,
        extreme,
    };
    let Some((span, now)) = read_axis(&source, devices, raw) else {
        return (still(extreme), CaptureOutcome::Pending);
    };
    let farther = if (now - released).abs() > (extreme - released).abs() {
        now
    } else {
        extreme
    };
    let back_at_rest = f64::from((now - released).abs()) / span <= RETURN_TOLERANCE;
    if back_at_rest {
        let binding = PedalBinding {
            source,
            released,
            pressed: farther,
        };
        (
            Capture::Idle,
            CaptureOutcome::Bound(Assignment::Pedal(pedal, binding)),
        )
    } else {
        (still(farther), CaptureOutcome::Pending)
    }
}

/// The axis's range width and current reading, when its device has real data.
fn read_axis(source: &AxisRef, devices: &[DeviceInfo], raw: &RawSnapshot) -> Option<(f64, i32)> {
    let device = devices.iter().find(|d| d.id == source.device)?;
    let info = device.axis(source.axis)?;
    if info.span() <= 0.0 {
        return None;
    }
    match data_for(device, raw) {
        Data::Live(values) => values
            .iter()
            .find(|v| v.axis == source.axis)
            .map(|v| (info.span(), v.raw)),
        Data::Missing | Data::Unavailable(_) | Data::NoData => None,
    }
}

/// Adds each device that is sending data now and was not in the baseline yet. A device that
/// only starts reporting after the capture began gets its baseline from its first report.
fn remember_first_real_readings(
    baseline: &mut RawSnapshot,
    devices: &[DeviceInfo],
    raw: &RawSnapshot,
) {
    for device in devices {
        let known = baseline.devices.iter().any(|s| s.device == device.id);
        if known {
            continue;
        }
        if let Data::Live(values) = data_for(device, raw) {
            baseline.devices.push(DeviceSnapshot {
                device: device.id.clone(),
                reading: Reading::Live(values.to_vec()),
            });
        }
    }
}

struct Moved {
    source: AxisRef,
    rest: i32,
    now: i32,
    /// The axis's reported range, low end first.
    range: (i32, i32),
}

/// The axis that has travelled furthest from its baseline, if any has passed the threshold.
/// On a tie the first device and axis in listing order wins.
fn furthest_moved(
    baseline: &RawSnapshot,
    devices: &[DeviceInfo],
    raw: &RawSnapshot,
    threshold: f64,
) -> Option<Moved> {
    let mut best: Option<(f64, Moved)> = None;
    for device in devices {
        let Data::Live(now_values) = data_for(device, raw) else {
            continue;
        };
        let Some(Reading::Live(rest_values)) = baseline
            .devices
            .iter()
            .find(|s| s.device == device.id)
            .map(|s| &s.reading)
        else {
            continue;
        };
        for info in &device.axes {
            if info.span() <= 0.0 {
                continue;
            }
            let rest = rest_values
                .iter()
                .find(|v| v.axis == info.axis)
                .map(|v| v.raw);
            let now = now_values
                .iter()
                .find(|v| v.axis == info.axis)
                .map(|v| v.raw);
            let (Some(rest), Some(now)) = (rest, now) else {
                continue;
            };
            let travel = f64::from((now - rest).abs()) / info.span();
            let beats_best = best.as_ref().is_none_or(|(furthest, _)| travel > *furthest);
            if travel >= threshold && beats_best {
                let moved = Moved {
                    source: AxisRef {
                        device: device.id.clone(),
                        axis: info.axis,
                    },
                    rest,
                    now,
                    range: (info.min, info.max),
                };
                best = Some((travel, moved));
            }
        }
    }
    best.map(|(_, moved)| moved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::fixtures::*;
    use crate::input::Axis;

    const AXES: [Axis; 4] = [Axis::X, Axis::Y, Axis::Rz, Axis::Slider1];

    fn devices() -> Vec<DeviceInfo> {
        vec![device("D", &AXES)]
    }

    /// One snapshot of device "D": wheel, accelerator, brake, clutch.
    fn reading(x: i32, y: i32, rz: i32, s1: i32) -> RawSnapshot {
        snap(vec![live(
            "D",
            &[
                (Axis::X, x),
                (Axis::Y, y),
                (Axis::Rz, rz),
                (Axis::Slider1, s1),
            ],
        )])
    }

    fn placeholder() -> RawSnapshot {
        reading(MID, MID, MID, MID)
    }

    /// Wheel centered, pedals released at the high end, as the owner's Fanatec seems to read.
    fn rest_high() -> RawSnapshot {
        reading(MID, 65535, 65535, 65535)
    }

    fn drive(
        start: Capture,
        devices: &[DeviceInfo],
        snapshots: &[RawSnapshot],
    ) -> (Capture, Vec<Assignment>) {
        let mut capture = start;
        let mut bound = Vec::new();
        for raw in snapshots {
            let (next, outcome) = step(capture, devices, raw);
            capture = next;
            if let CaptureOutcome::Bound(assignment) = outcome {
                bound.push(assignment);
            }
        }
        (capture, bound)
    }

    fn only_pedal(bound: &[Assignment]) -> (Pedal, PedalBinding) {
        match bound {
            [Assignment::Pedal(pedal, binding)] => (*pedal, binding.clone()),
            other => panic!("expected exactly one pedal assignment, got {other:?}"),
        }
    }

    #[test]
    fn a_pedal_that_reads_high_at_rest_binds_with_released_high_and_pressed_low() {
        let press = [
            rest_high(),
            reading(MID, 65535, 65535, 65535),
            reading(MID, 40000, 65535, 65535),
            reading(MID, 10000, 65535, 65535),
            reading(MID, 0, 65535, 65535),
            reading(MID, 20000, 65535, 65535),
            reading(MID, 65000, 65535, 65535),
        ];
        let (capture, bound) = drive(Capture::start(Control::Throttle), &devices(), &press);
        let (pedal, binding) = only_pedal(&bound);
        assert_eq!(pedal, Pedal::Throttle);
        assert_eq!(binding.source.axis, Axis::Y);
        assert_eq!(binding.released, 65535);
        assert_eq!(binding.pressed, 0);
        assert!(capture.is_idle());
    }

    #[test]
    fn a_pedal_that_reads_low_at_rest_binds_with_released_low_and_pressed_high() {
        let rest = reading(MID, 0, 0, 0);
        let press = [
            rest.clone(),
            reading(MID, 0, 30000, 0),
            reading(MID, 0, 65535, 0),
            reading(MID, 0, 30000, 0),
            reading(MID, 0, 500, 0),
        ];
        let (_, bound) = drive(Capture::start(Control::Brake), &devices(), &press);
        let (pedal, binding) = only_pedal(&bound);
        assert_eq!(pedal, Pedal::Brake);
        assert_eq!(binding.source.axis, Axis::Rz);
        assert_eq!(binding.released, 0);
        assert_eq!(binding.pressed, 65535);
    }

    #[test]
    fn nothing_binds_until_the_pedal_has_come_back_to_rest() {
        let held = [
            rest_high(),
            reading(MID, 20000, 65535, 65535),
            reading(MID, 0, 65535, 65535),
            reading(MID, 0, 65535, 65535),
            reading(MID, 30000, 65535, 65535),
        ];
        let (capture, bound) = drive(Capture::start(Control::Throttle), &devices(), &held);
        assert!(bound.is_empty());
        assert_eq!(
            capture.status(),
            CaptureStatus::Tracking {
                control: Control::Throttle
            }
        );
    }

    #[test]
    fn the_pressed_end_is_the_furthest_the_pedal_travelled_not_the_last_reading() {
        let press = [
            rest_high(),
            reading(MID, 30000, 65535, 65535),
            reading(MID, 2000, 65535, 65535),
            reading(MID, 30000, 65535, 65535),
            reading(MID, 65535, 65535, 65535),
        ];
        let (_, bound) = drive(Capture::start(Control::Throttle), &devices(), &press);
        assert_eq!(only_pedal(&bound).1.pressed, 2000);
    }

    #[test]
    fn small_movement_below_the_threshold_does_not_pick_an_axis() {
        let wobble = [
            rest_high(),
            reading(MID + 3000, 65535 - 3000, 65535, 65535),
            reading(MID - 3000, 65535 - 8000, 65535, 65535),
        ];
        let (capture, bound) = drive(Capture::start(Control::Throttle), &devices(), &wobble);
        assert!(bound.is_empty());
        assert_eq!(
            capture.status(),
            CaptureStatus::Waiting {
                control: Control::Throttle
            }
        );
    }

    #[test]
    fn a_placeholder_is_never_taken_as_the_resting_baseline() {
        // The device is silent for a while, then reports its real rest state, then the pedal moves.
        let press = [
            placeholder(),
            placeholder(),
            rest_high(),
            reading(MID, 30000, 65535, 65535),
            reading(MID, 0, 65535, 65535),
            reading(MID, 65535, 65535, 65535),
        ];
        let (_, bound) = drive(Capture::start(Control::Throttle), &devices(), &press);
        let (_, binding) = only_pedal(&bound);
        assert_eq!(
            binding.released, 65535,
            "rest was the real report, not the placeholder 32767"
        );
        assert_eq!(binding.pressed, 0);
    }

    #[test]
    fn the_placeholder_to_first_report_jump_does_not_pick_an_axis() {
        // Every axis jumps from 32767 to its real rest value. That is not the user moving anything.
        let (capture, bound) = drive(
            Capture::start(Control::Throttle),
            &devices(),
            &[placeholder(), placeholder(), rest_high(), rest_high()],
        );
        assert!(bound.is_empty());
        assert_eq!(
            capture.status(),
            CaptureStatus::Waiting {
                control: Control::Throttle
            }
        );
    }

    #[test]
    fn a_silent_second_controller_is_ignored_while_the_first_one_moves() {
        let two = vec![device("A", &AXES), device("B", &AXES)];
        let both = |a: RawSnapshot| {
            let mut devices = a.devices;
            devices.push(live(
                "B",
                &[
                    (Axis::X, MID),
                    (Axis::Y, MID),
                    (Axis::Rz, MID),
                    (Axis::Slider1, MID),
                ],
            ));
            snap(devices)
        };
        let a = |x, y, rz, s1| {
            snap(vec![live(
                "A",
                &[
                    (Axis::X, x),
                    (Axis::Y, y),
                    (Axis::Rz, rz),
                    (Axis::Slider1, s1),
                ],
            )])
        };
        let press = [
            both(a(MID, 65535, 65535, 65535)),
            both(a(MID, 20000, 65535, 65535)),
            both(a(MID, 0, 65535, 65535)),
            both(a(MID, 65535, 65535, 65535)),
        ];
        let (_, bound) = drive(Capture::start(Control::Throttle), &two, &press);
        let (_, binding) = only_pedal(&bound);
        assert_eq!(binding.source.device, id("A"));
        assert_eq!(binding.source.axis, Axis::Y);
    }

    #[test]
    fn the_axis_that_moved_furthest_is_picked_when_two_pass_the_threshold_together() {
        let press = [
            rest_high(),
            // Brake dropped 30000, throttle dropped 45000 in the same step.
            reading(MID, 65535 - 45000, 65535 - 30000, 65535),
            reading(MID, 0, 65535 - 30000, 65535),
            reading(MID, 65535, 65535, 65535),
        ];
        let (_, bound) = drive(Capture::start(Control::Throttle), &devices(), &press);
        assert_eq!(only_pedal(&bound).1.source.axis, Axis::Y);
    }

    #[test]
    fn moving_a_different_pedal_than_asked_for_still_binds_the_axis_that_moved() {
        // Assignment is by what moved, not by what the prompt said.
        let press = [
            rest_high(),
            reading(MID, 65535, 20000, 65535),
            reading(MID, 65535, 0, 65535),
            reading(MID, 65535, 65535, 65535),
        ];
        let (_, bound) = drive(Capture::start(Control::Clutch), &devices(), &press);
        let (pedal, binding) = only_pedal(&bound);
        assert_eq!(pedal, Pedal::Clutch);
        assert_eq!(binding.source.axis, Axis::Rz);
    }

    #[test]
    fn steering_turned_toward_lower_values_has_full_left_at_the_low_end() {
        let turn = [rest_high(), reading(MID - 20000, 65535, 65535, 65535)];
        let (capture, bound) = drive(Capture::start(Control::Steering), &devices(), &turn);
        assert_eq!(
            bound,
            vec![Assignment::Steering(SteeringBinding {
                source: AxisRef {
                    device: id("D"),
                    axis: Axis::X
                },
                full_left: 0,
                full_right: 65535,
            })]
        );
        assert!(capture.is_idle());
    }

    #[test]
    fn steering_turned_toward_higher_values_has_full_left_at_the_high_end() {
        let turn = [rest_high(), reading(MID + 20000, 65535, 65535, 65535)];
        let (_, bound) = drive(Capture::start(Control::Steering), &devices(), &turn);
        match bound.as_slice() {
            [Assignment::Steering(binding)] => {
                assert_eq!(binding.full_left, 65535);
                assert_eq!(binding.full_right, 0);
            }
            other => panic!("expected one steering assignment, got {other:?}"),
        }
    }

    #[test]
    fn steering_finishes_at_once_without_waiting_for_the_wheel_to_come_back() {
        let turn = [rest_high(), reading(MID - 30000, 65535, 65535, 65535)];
        let (capture, bound) = drive(Capture::start(Control::Steering), &devices(), &turn);
        assert_eq!(bound.len(), 1);
        assert!(capture.is_idle());
    }

    #[test]
    fn a_cancelled_capture_ignores_everything_that_moves_afterward() {
        let press = [
            rest_high(),
            reading(MID, 20000, 65535, 65535),
            reading(MID, 0, 65535, 65535),
            reading(MID, 65535, 65535, 65535),
        ];
        let (capture, _) = drive(Capture::start(Control::Throttle), &devices(), &press[..2]);
        assert!(!capture.is_idle());
        // Cancel is the caller dropping the state back to Idle.
        let (capture, bound) = drive(Capture::Idle, &devices(), &press[2..]);
        assert!(bound.is_empty());
        assert!(capture.is_idle());
    }

    #[test]
    fn a_tracked_pedal_waits_while_its_device_has_no_reading() {
        let press = [
            rest_high(),
            reading(MID, 20000, 65535, 65535),
            snap(vec![failed("D")]),
            reading(MID, 0, 65535, 65535),
            reading(MID, 65535, 65535, 65535),
        ];
        let (_, bound) = drive(Capture::start(Control::Throttle), &devices(), &press);
        assert_eq!(only_pedal(&bound).1.pressed, 0);
    }

    #[test]
    fn a_capture_does_nothing_when_no_device_is_attached() {
        let (capture, bound) = drive(
            Capture::start(Control::Throttle),
            &[],
            &[RawSnapshot::default(), RawSnapshot::default()],
        );
        assert!(bound.is_empty());
        assert_eq!(
            capture.status(),
            CaptureStatus::Waiting {
                control: Control::Throttle
            }
        );
    }
}

//! A scripted stand-in for a wheel and pedals, for running the app and its tests with no
//! controller attached. It never touches Win32 and creates no operating-system device.
//!
//! The timeline, from the moment the backend is created:
//!
//! - `WARMUP` (1 s): every axis reads the midpoint, as a real base does until its first report.
//! - Then a cycle of five segments, `SEGMENT` (4 s) each. In every segment the device is quiet
//!   for `QUIET` (2 s), then one axis makes a single excursion over `EXCURSION` (2 s) while every
//!   other axis stays at rest. In order: throttle (Y), brake (Rz), clutch (Slider1), the wheel
//!   toward 0 (X), the wheel toward 65535 (X). Pedals rest at 65535 and press down to 0.
//!
//! One axis at a time with quiet gaps lets a script press Assign in a gap and know which axis
//! the next excursion belongs to.

use std::time::{Duration, Instant};

use rso_core::{
    Axis, AxisInfo, AxisValue, DeviceId, DeviceInfo, DeviceSnapshot, RawSnapshot, Reading,
};

use crate::InputBackend;

pub const DEVICE_ID: &str = "SIMULATED-WHEEL";
pub const WARMUP: Duration = Duration::from_millis(1000);
pub const SEGMENT: Duration = Duration::from_millis(4000);
pub const QUIET: Duration = Duration::from_millis(2000);
pub const EXCURSION: Duration = Duration::from_millis(2000);
/// Of the excursion, time spent moving out, and time spent moving back. The rest is a hold.
const RAMP: Duration = Duration::from_millis(700);

const MIN: i32 = 0;
const MAX: i32 = 65535;
const CENTER: i32 = 32767;
const PEDAL_REST: i32 = MAX;

/// Axes in the order the device reports them.
const AXES: [(Axis, &str); 4] = [
    (Axis::X, "X Axis"),
    (Axis::Y, "Y Axis"),
    (Axis::Rz, "Z Rotation"),
    (Axis::Slider1, "Slider"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Segment {
    Throttle,
    Brake,
    Clutch,
    WheelLow,
    WheelHigh,
}

const SEGMENTS: [Segment; 5] = [
    Segment::Throttle,
    Segment::Brake,
    Segment::Clutch,
    Segment::WheelLow,
    Segment::WheelHigh,
];

pub struct SimulatedBackend {
    started: Instant,
    info: DeviceInfo,
}

impl SimulatedBackend {
    pub fn new() -> SimulatedBackend {
        SimulatedBackend {
            started: Instant::now(),
            info: DeviceInfo {
                id: DeviceId::new(DEVICE_ID.into()),
                name: "Simulated Wheel".into(),
                axes: AXES
                    .iter()
                    .map(|&(axis, name)| AxisInfo {
                        axis,
                        name: name.into(),
                        min: MIN,
                        max: MAX,
                    })
                    .collect(),
            },
        }
    }

    /// What the device reads `elapsed` after it was created.
    pub fn poll_at(&self, elapsed: Duration) -> RawSnapshot {
        let values = axis_values(elapsed)
            .into_iter()
            .map(|(axis, raw)| AxisValue { axis, raw })
            .collect();
        RawSnapshot {
            devices: vec![DeviceSnapshot {
                device: self.info.id.clone(),
                reading: Reading::Live(values),
            }],
        }
    }
}

impl Default for SimulatedBackend {
    fn default() -> Self {
        SimulatedBackend::new()
    }
}

impl InputBackend for SimulatedBackend {
    fn devices(&self) -> Vec<DeviceInfo> {
        vec![self.info.clone()]
    }

    fn poll(&mut self) -> RawSnapshot {
        self.poll_at(self.started.elapsed())
    }

    fn refresh(&mut self) -> bool {
        false
    }
}

/// Raw readings in `AXES` order.
fn axis_values(elapsed: Duration) -> [(Axis, i32); 4] {
    let Some(after_warmup) = elapsed.checked_sub(WARMUP) else {
        return AXES.map(|(axis, _)| (axis, CENTER));
    };
    let cycle = SEGMENT * SEGMENTS.len() as u32;
    let into_cycle = Duration::from_nanos((after_warmup.as_nanos() % cycle.as_nanos()) as u64);
    let index = (into_cycle.as_nanos() / SEGMENT.as_nanos()) as usize;
    let into_segment = Duration::from_nanos((into_cycle.as_nanos() % SEGMENT.as_nanos()) as u64);
    let out = excursion(into_segment.saturating_sub(QUIET));
    let in_quiet = into_segment < QUIET;
    let active = if in_quiet {
        None
    } else {
        SEGMENTS.get(index).copied()
    };

    let pedal = |segment| {
        if active == Some(segment) {
            lerp(PEDAL_REST, MIN, out)
        } else {
            PEDAL_REST
        }
    };
    let wheel = match active {
        Some(Segment::WheelLow) => lerp(CENTER, MIN, out),
        Some(Segment::WheelHigh) => lerp(CENTER, MAX, out),
        _ => CENTER,
    };
    [
        (Axis::X, wheel),
        (Axis::Y, pedal(Segment::Throttle)),
        (Axis::Rz, pedal(Segment::Brake)),
        (Axis::Slider1, pedal(Segment::Clutch)),
    ]
}

/// 0.0 at rest, rising over `RAMP` to 1.0, held, then falling back over `RAMP`.
fn excursion(into: Duration) -> f64 {
    if into >= EXCURSION {
        return 0.0;
    }
    let ramp = RAMP.as_secs_f64();
    let t = into.as_secs_f64();
    let end = EXCURSION.as_secs_f64();
    if t < ramp {
        t / ramp
    } else if t > end - ramp {
        (end - t) / ramp
    } else {
        1.0
    }
}

fn lerp(from: i32, to: i32, t: f64) -> i32 {
    (f64::from(from) + (f64::from(to) - f64::from(from)) * t).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use rso_core::{data_for, Data};

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// Reading of one axis at `elapsed`.
    fn read(axis: Axis, elapsed: Duration) -> i32 {
        axis_values(elapsed)
            .into_iter()
            .find(|&(a, _)| a == axis)
            .map(|(_, raw)| raw)
            .unwrap()
    }

    /// Start of segment `index`, counted from device creation.
    fn segment_start(index: u64) -> Duration {
        WARMUP + SEGMENT * index as u32
    }

    #[test]
    fn it_has_one_device_with_the_four_axes_over_the_full_range() {
        let backend = SimulatedBackend::new();
        let devices = backend.devices();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].name, "Simulated Wheel");
        let axes: Vec<_> = devices[0].axes.iter().map(|a| a.axis).collect();
        assert_eq!(axes, vec![Axis::X, Axis::Y, Axis::Rz, Axis::Slider1]);
        assert!(devices[0].axes.iter().all(|a| a.min == 0 && a.max == 65535));
    }

    #[test]
    fn it_starts_as_a_placeholder_that_the_core_treats_as_no_data() {
        let backend = SimulatedBackend::new();
        let device = backend.devices().remove(0);
        for at in [0, 500, 999] {
            let raw = backend.poll_at(ms(at));
            assert_eq!(data_for(&device, &raw), Data::NoData, "at {at} ms");
        }
    }

    #[test]
    fn after_the_warmup_it_reports_real_data_with_pedals_released_high_and_the_wheel_centered() {
        let backend = SimulatedBackend::new();
        let device = backend.devices().remove(0);
        let raw = backend.poll_at(WARMUP);
        assert!(matches!(data_for(&device, &raw), Data::Live(_)));
        assert_eq!(read(Axis::X, WARMUP), 32767);
        for pedal in [Axis::Y, Axis::Rz, Axis::Slider1] {
            assert_eq!(read(pedal, WARMUP), 65535);
        }
    }

    #[test]
    fn each_segment_moves_exactly_its_own_axis_and_the_others_stay_at_rest() {
        let moving = [Axis::Y, Axis::Rz, Axis::Slider1, Axis::X, Axis::X];
        for (index, &mover) in moving.iter().enumerate() {
            let hold = segment_start(index as u64) + QUIET + ms(1000);
            for axis in [Axis::X, Axis::Y, Axis::Rz, Axis::Slider1] {
                let rest = if axis == Axis::X { 32767 } else { 65535 };
                let value = read(axis, hold);
                if axis == mover {
                    assert_ne!(value, rest, "segment {index} should move {axis:?}");
                } else {
                    assert_eq!(value, rest, "segment {index} must leave {axis:?} alone");
                }
            }
        }
    }

    #[test]
    fn pedals_press_to_zero_and_the_wheel_reaches_both_ends() {
        let hold = |index| segment_start(index) + QUIET + ms(1000);
        assert_eq!(read(Axis::Y, hold(0)), 0);
        assert_eq!(read(Axis::Rz, hold(1)), 0);
        assert_eq!(read(Axis::Slider1, hold(2)), 0);
        assert_eq!(read(Axis::X, hold(3)), 0);
        assert_eq!(read(Axis::X, hold(4)), 65535);
    }

    #[test]
    fn every_axis_is_at_rest_through_the_quiet_gap_of_every_segment() {
        for index in 0..5 {
            for offset in [0, 1000, 1999] {
                let at = segment_start(index) + ms(offset);
                assert_eq!(read(Axis::X, at), 32767);
                for pedal in [Axis::Y, Axis::Rz, Axis::Slider1] {
                    assert_eq!(read(pedal, at), 65535, "segment {index} at +{offset} ms");
                }
            }
        }
    }

    #[test]
    fn the_cycle_repeats_after_five_segments() {
        let cycle = SEGMENT * 5;
        for at in [1500, 4300, 9100, 14250, 18999] {
            let first = WARMUP + ms(at);
            assert_eq!(axis_values(first), axis_values(first + cycle));
            assert_eq!(axis_values(first), axis_values(first + cycle * 7));
        }
    }

    #[test]
    fn a_pedal_excursion_is_a_smooth_press_hold_and_release() {
        let start = segment_start(0) + QUIET;
        let at = |offset| read(Axis::Y, start + ms(offset));
        assert_eq!(at(0), 65535);
        assert!(at(350) < 65535 && at(350) > 0);
        assert_eq!(at(700), 0);
        assert_eq!(at(1000), 0);
        assert!(at(1650) > 0 && at(1650) < 65535);
        assert!(at(1999) > 60000);
    }

    #[test]
    fn it_never_reports_a_change_of_devices() {
        let mut backend = SimulatedBackend::new();
        assert!(!backend.refresh());
        assert_eq!(backend.devices().len(), 1);
    }
}

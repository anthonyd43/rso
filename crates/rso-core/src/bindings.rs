//! Which device axis drives which control, and how raw readings become pedal and steering values.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::input::{data_for, Axis, Data, DeviceId, DeviceInfo, RawSnapshot};
use crate::{Steer, Unit};

pub const DEFAULT_STEERING_RANGE_DEG: u16 = 900;
pub const MIN_STEERING_RANGE_DEG: u16 = 90;
pub const MAX_STEERING_RANGE_DEG: u16 = 3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Control {
    Throttle,
    Brake,
    Clutch,
    Steering,
}

impl Control {
    pub const ALL: [Control; 4] = [
        Control::Throttle,
        Control::Brake,
        Control::Clutch,
        Control::Steering,
    ];
}

/// The controls that are pedals. A pedal and the wheel are bound differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pedal {
    Throttle,
    Brake,
    Clutch,
}

impl Pedal {
    pub fn control(self) -> Control {
        match self {
            Pedal::Throttle => Control::Throttle,
            Pedal::Brake => Control::Brake,
            Pedal::Clutch => Control::Clutch,
        }
    }
}

/// One axis of one device. Devices are told apart by id, never by name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AxisRef {
    pub device: DeviceId,
    pub axis: Axis,
}

/// `released` and `pressed` are raw readings. Which one is larger says which way the pedal
/// reads, so there is no separate invert flag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PedalBinding {
    pub source: AxisRef,
    pub released: i32,
    pub pressed: i32,
}

/// `full_left` and `full_right` are raw readings, so the larger one may be either.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteeringBinding {
    pub source: AxisRef,
    pub full_left: i32,
    pub full_right: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ControlBindings {
    pub throttle: Option<PedalBinding>,
    pub brake: Option<PedalBinding>,
    pub clutch: Option<PedalBinding>,
    pub steering: Option<SteeringBinding>,
    /// Lock to lock. The base's own setting, which DirectInput does not report, so the user enters it.
    pub steering_range_deg: u16,
}

impl Default for ControlBindings {
    fn default() -> Self {
        ControlBindings {
            throttle: None,
            brake: None,
            clutch: None,
            steering: None,
            steering_range_deg: DEFAULT_STEERING_RANGE_DEG,
        }
    }
}

/// What a finished press-to-assign produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Assignment {
    Pedal(Pedal, PedalBinding),
    Steering(SteeringBinding),
}

impl Assignment {
    pub fn control(&self) -> Control {
        match self {
            Assignment::Pedal(pedal, _) => pedal.control(),
            Assignment::Steering(_) => Control::Steering,
        }
    }

    pub fn source(&self) -> &AxisRef {
        match self {
            Assignment::Pedal(_, binding) => &binding.source,
            Assignment::Steering(binding) => &binding.source,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RangeError {
    pub degrees: u16,
}

impl fmt::Display for RangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} degrees is outside {} to {}",
            self.degrees, MIN_STEERING_RANGE_DEG, MAX_STEERING_RANGE_DEG
        )
    }
}

impl std::error::Error for RangeError {}

impl ControlBindings {
    pub fn source(&self, control: Control) -> Option<&AxisRef> {
        match control {
            Control::Throttle => self.throttle.as_ref().map(|b| &b.source),
            Control::Brake => self.brake.as_ref().map(|b| &b.source),
            Control::Clutch => self.clutch.as_ref().map(|b| &b.source),
            Control::Steering => self.steering.as_ref().map(|b| &b.source),
        }
    }

    pub fn clear(&mut self, control: Control) {
        match control {
            Control::Throttle => self.throttle = None,
            Control::Brake => self.brake = None,
            Control::Clutch => self.clutch = None,
            Control::Steering => self.steering = None,
        }
    }

    /// Binds the control. Any other control on the same axis is cleared, so one axis never
    /// drives two controls. Returns the controls that were cleared.
    pub fn assign(&mut self, assignment: Assignment) -> Vec<Control> {
        let control = assignment.control();
        let cleared: Vec<Control> = Control::ALL
            .into_iter()
            .filter(|&other| other != control && self.source(other) == Some(assignment.source()))
            .collect();
        for other in &cleared {
            self.clear(*other);
        }
        match assignment {
            Assignment::Pedal(Pedal::Throttle, binding) => self.throttle = Some(binding),
            Assignment::Pedal(Pedal::Brake, binding) => self.brake = Some(binding),
            Assignment::Pedal(Pedal::Clutch, binding) => self.clutch = Some(binding),
            Assignment::Steering(binding) => self.steering = Some(binding),
        }
        cleared
    }

    pub fn set_steering_range(&mut self, degrees: u16) -> Result<(), RangeError> {
        if !(MIN_STEERING_RANGE_DEG..=MAX_STEERING_RANGE_DEG).contains(&degrees) {
            return Err(RangeError { degrees });
        }
        self.steering_range_deg = degrees;
        Ok(())
    }
}

/// Every control's value at one moment. `None` means no value: the control is unbound, its
/// device is unavailable, or the device has sent nothing yet.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InputSample {
    pub at_micros: u64,
    pub throttle: Option<Unit>,
    pub brake: Option<Unit>,
    pub clutch: Option<Unit>,
    pub steering: Option<Steer>,
}

pub fn resolve(
    bindings: &ControlBindings,
    devices: &[DeviceInfo],
    raw: &RawSnapshot,
    at_micros: u64,
) -> InputSample {
    let pedal = |binding: &Option<PedalBinding>| {
        let binding = binding.as_ref()?;
        let value = raw_value(&binding.source, devices, raw)?;
        fraction_between(binding.released, binding.pressed, value).map(|t| Unit::new(t as f32))
    };
    let steering = bindings.steering.as_ref().and_then(|binding| {
        let value = raw_value(&binding.source, devices, raw)?;
        let t = fraction_between(binding.full_left, binding.full_right, value)?;
        Some(Steer::new((t * 2.0 - 1.0) as f32))
    });
    InputSample {
        at_micros,
        throttle: pedal(&bindings.throttle),
        brake: pedal(&bindings.brake),
        clutch: pedal(&bindings.clutch),
        steering,
    }
}

/// The axis's raw reading, or `None` when its device is gone, failed, or has sent no data yet.
fn raw_value(source: &AxisRef, devices: &[DeviceInfo], raw: &RawSnapshot) -> Option<i32> {
    let device = devices.iter().find(|d| d.id == source.device)?;
    match data_for(device, raw) {
        Data::Live(values) => values.iter().find(|v| v.axis == source.axis).map(|v| v.raw),
        Data::Missing | Data::Unavailable(_) | Data::NoData => None,
    }
}

/// Where `value` sits between `from` (0.0) and `to` (1.0). `None` when the two ends are equal.
fn fraction_between(from: i32, to: i32, value: i32) -> Option<f64> {
    if from == to {
        return None;
    }
    Some((f64::from(value) - f64::from(from)) / (f64::from(to) - f64::from(from)))
}

#[cfg(test)]
pub(crate) mod fixtures {
    //! Builders shared by the unit tests of this crate.
    use crate::input::{
        Axis, AxisInfo, AxisValue, DeviceId, DeviceInfo, DeviceSnapshot, RawSnapshot, Reading,
    };

    pub const MID: i32 = 32767;

    pub fn id(text: &str) -> DeviceId {
        DeviceId::new(text.into())
    }

    /// A device with the given axes, each over 0..65535.
    pub fn device(device: &str, axes: &[Axis]) -> DeviceInfo {
        DeviceInfo {
            id: id(device),
            name: format!("Device {device}"),
            axes: axes
                .iter()
                .map(|&axis| AxisInfo {
                    axis,
                    name: axis.label().into(),
                    min: 0,
                    max: 65535,
                })
                .collect(),
        }
    }

    pub fn live(device: &str, values: &[(Axis, i32)]) -> DeviceSnapshot {
        DeviceSnapshot {
            device: id(device),
            reading: Reading::Live(
                values
                    .iter()
                    .map(|&(axis, raw)| AxisValue { axis, raw })
                    .collect(),
            ),
        }
    }

    pub fn failed(device: &str) -> DeviceSnapshot {
        DeviceSnapshot {
            device: id(device),
            reading: Reading::Unavailable {
                detail: "gone".into(),
            },
        }
    }

    pub fn snap(devices: Vec<DeviceSnapshot>) -> RawSnapshot {
        RawSnapshot { devices }
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;

    fn axis(device: &str, axis: Axis) -> AxisRef {
        AxisRef {
            device: id(device),
            axis,
        }
    }

    fn pedal(device: &str, axis_: Axis, released: i32, pressed: i32) -> PedalBinding {
        PedalBinding {
            source: axis(device, axis_),
            released,
            pressed,
        }
    }

    fn wheel_and_pedals() -> DeviceInfo {
        device("D", &[Axis::X, Axis::Y, Axis::Rz, Axis::Slider1])
    }

    #[test]
    fn a_pedal_that_reads_high_at_rest_maps_released_to_zero_and_pressed_to_one() {
        let bindings = ControlBindings {
            throttle: Some(pedal("D", Axis::Y, 65535, 0)),
            ..Default::default()
        };
        let devices = [wheel_and_pedals()];
        let at = |raw| {
            let raw = snap(vec![live("D", &[(Axis::X, 100), (Axis::Y, raw)])]);
            resolve(&bindings, &devices, &raw, 0).throttle
        };
        assert_eq!(at(65535), Some(Unit::ZERO));
        assert_eq!(at(0), Some(Unit::ONE));
        assert!((at(32767).unwrap().get() - 0.5).abs() < 1e-3);
    }

    #[test]
    fn a_pedal_that_reads_low_at_rest_maps_the_same_way() {
        let bindings = ControlBindings {
            brake: Some(pedal("D", Axis::Rz, 0, 65535)),
            ..Default::default()
        };
        let devices = [wheel_and_pedals()];
        let at = |raw| {
            let raw = snap(vec![live("D", &[(Axis::X, 100), (Axis::Rz, raw)])]);
            resolve(&bindings, &devices, &raw, 0).brake
        };
        assert_eq!(at(0), Some(Unit::ZERO));
        assert_eq!(at(65535), Some(Unit::ONE));
    }

    #[test]
    fn a_pedal_reading_beyond_its_calibrated_ends_is_clamped() {
        let bindings = ControlBindings {
            clutch: Some(pedal("D", Axis::Slider1, 60000, 5000)),
            ..Default::default()
        };
        let devices = [wheel_and_pedals()];
        let at = |raw| {
            let raw = snap(vec![live("D", &[(Axis::X, 100), (Axis::Slider1, raw)])]);
            resolve(&bindings, &devices, &raw, 0).clutch
        };
        assert_eq!(at(65535), Some(Unit::ZERO));
        assert_eq!(at(0), Some(Unit::ONE));
    }

    #[test]
    fn a_pedal_calibrated_with_equal_ends_has_no_value() {
        let bindings = ControlBindings {
            throttle: Some(pedal("D", Axis::Y, 500, 500)),
            ..Default::default()
        };
        let raw = snap(vec![live("D", &[(Axis::X, 100), (Axis::Y, 500)])]);
        assert_eq!(
            resolve(&bindings, &[wheel_and_pedals()], &raw, 0).throttle,
            None
        );
    }

    #[test]
    fn steering_is_minus_one_at_full_left_and_plus_one_at_full_right_in_both_directions() {
        let devices = [wheel_and_pedals()];
        for (left, right) in [(0, 65535), (65535, 0)] {
            let bindings = ControlBindings {
                steering: Some(SteeringBinding {
                    source: axis("D", Axis::X),
                    full_left: left,
                    full_right: right,
                }),
                ..Default::default()
            };
            let at = |raw| {
                let raw = snap(vec![live("D", &[(Axis::X, raw), (Axis::Y, 0)])]);
                resolve(&bindings, &devices, &raw, 0)
                    .steering
                    .unwrap()
                    .get()
            };
            assert_eq!(at(left), -1.0);
            assert_eq!(at(right), 1.0);
            assert!(at(32767).abs() < 1e-3);
        }
    }

    #[test]
    fn an_unbound_control_has_no_value() {
        let raw = snap(vec![live("D", &[(Axis::X, 1), (Axis::Y, 2)])]);
        let sample = resolve(&ControlBindings::default(), &[wheel_and_pedals()], &raw, 7);
        assert_eq!(
            sample,
            InputSample {
                at_micros: 7,
                throttle: None,
                brake: None,
                clutch: None,
                steering: None
            }
        );
    }

    #[test]
    fn a_device_that_has_sent_nothing_yet_gives_no_value_instead_of_half_throttle() {
        let bindings = ControlBindings {
            throttle: Some(pedal("D", Axis::Y, 65535, 0)),
            ..Default::default()
        };
        let placeholder = snap(vec![live(
            "D",
            &[
                (Axis::X, MID),
                (Axis::Y, MID),
                (Axis::Rz, MID),
                (Axis::Slider1, MID),
            ],
        )]);
        let sample = resolve(&bindings, &[wheel_and_pedals()], &placeholder, 0);
        assert_eq!(sample.throttle, None);
    }

    #[test]
    fn a_failed_or_missing_device_gives_no_value_and_does_not_disturb_the_other_device() {
        let bindings = ControlBindings {
            throttle: Some(pedal("A", Axis::Y, 65535, 0)),
            brake: Some(pedal("B", Axis::Y, 65535, 0)),
            clutch: Some(pedal("C", Axis::Y, 65535, 0)),
            ..Default::default()
        };
        let devices = [device("A", &[Axis::Y]), device("B", &[Axis::Y])];
        let raw = snap(vec![failed("A"), live("B", &[(Axis::Y, 0)])]);
        let sample = resolve(&bindings, &devices, &raw, 0);
        assert_eq!(sample.throttle, None);
        assert_eq!(sample.brake, Some(Unit::ONE));
        assert_eq!(sample.clutch, None);
    }

    #[test]
    fn a_binding_to_an_axis_the_device_no_longer_reports_has_no_value() {
        let bindings = ControlBindings {
            brake: Some(pedal("D", Axis::Rz, 65535, 0)),
            ..Default::default()
        };
        let devices = [device("D", &[Axis::X, Axis::Y])];
        let raw = snap(vec![live("D", &[(Axis::X, 1), (Axis::Y, 2)])]);
        assert_eq!(resolve(&bindings, &devices, &raw, 0).brake, None);
    }

    #[test]
    fn binding_an_axis_already_used_by_another_control_clears_the_old_control() {
        let mut bindings = ControlBindings::default();
        assert!(bindings
            .assign(Assignment::Pedal(
                Pedal::Throttle,
                pedal("D", Axis::Y, 65535, 0)
            ))
            .is_empty());
        let cleared = bindings.assign(Assignment::Pedal(
            Pedal::Brake,
            pedal("D", Axis::Y, 65535, 0),
        ));
        assert_eq!(cleared, vec![Control::Throttle]);
        assert_eq!(bindings.throttle, None);
        assert!(bindings.brake.is_some());
    }

    #[test]
    fn rebinding_a_control_to_its_own_axis_clears_nothing() {
        let mut bindings = ControlBindings::default();
        bindings.assign(Assignment::Pedal(
            Pedal::Throttle,
            pedal("D", Axis::Y, 65535, 0),
        ));
        let cleared = bindings.assign(Assignment::Pedal(
            Pedal::Throttle,
            pedal("D", Axis::Y, 60000, 100),
        ));
        assert!(cleared.is_empty());
        assert_eq!(bindings.throttle.unwrap().released, 60000);
    }

    #[test]
    fn the_same_axis_number_on_another_device_is_a_different_axis() {
        let mut bindings = ControlBindings::default();
        bindings.assign(Assignment::Pedal(
            Pedal::Throttle,
            pedal("A", Axis::Y, 65535, 0),
        ));
        let cleared = bindings.assign(Assignment::Pedal(
            Pedal::Brake,
            pedal("B", Axis::Y, 65535, 0),
        ));
        assert!(cleared.is_empty());
        assert!(bindings.throttle.is_some() && bindings.brake.is_some());
    }

    #[test]
    fn the_wheel_can_displace_a_pedal_that_shared_its_axis() {
        let mut bindings = ControlBindings::default();
        bindings.assign(Assignment::Pedal(
            Pedal::Clutch,
            pedal("D", Axis::X, 0, 65535),
        ));
        let cleared = bindings.assign(Assignment::Steering(SteeringBinding {
            source: axis("D", Axis::X),
            full_left: 0,
            full_right: 65535,
        }));
        assert_eq!(cleared, vec![Control::Clutch]);
        assert_eq!(bindings.clutch, None);
    }

    #[test]
    fn clear_unbinds_one_control_and_leaves_the_rest() {
        let mut bindings = ControlBindings::default();
        bindings.assign(Assignment::Pedal(
            Pedal::Throttle,
            pedal("D", Axis::Y, 65535, 0),
        ));
        bindings.assign(Assignment::Pedal(
            Pedal::Brake,
            pedal("D", Axis::Rz, 65535, 0),
        ));
        bindings.clear(Control::Throttle);
        assert_eq!(bindings.throttle, None);
        assert!(bindings.brake.is_some());
    }

    #[test]
    fn the_steering_range_must_be_a_plausible_number_of_degrees() {
        let mut bindings = ControlBindings::default();
        assert_eq!(bindings.steering_range_deg, 900);
        assert_eq!(bindings.set_steering_range(1080), Ok(()));
        assert_eq!(bindings.steering_range_deg, 1080);
        assert_eq!(
            bindings.set_steering_range(0),
            Err(RangeError { degrees: 0 })
        );
        assert_eq!(
            bindings.set_steering_range(60000),
            Err(RangeError { degrees: 60000 })
        );
        assert_eq!(bindings.steering_range_deg, 1080);
    }
}

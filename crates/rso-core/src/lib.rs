//! Pure domain types for RSO. No I/O and no Win32 in this crate.

pub mod bindings;
pub mod capture;
pub mod config;
pub mod input;

use serde::Serialize;

pub use bindings::{
    resolve, Assignment, AxisRef, Control, ControlBindings, InputSample, Pedal, PedalBinding,
    RangeError, SteeringBinding, DEFAULT_STEERING_RANGE_DEG, MAX_STEERING_RANGE_DEG,
    MIN_STEERING_RANGE_DEG,
};
pub use capture::{step, Capture, CaptureOutcome, CaptureStatus, CAPTURE_TIMEOUT};
pub use config::{Config, ConfigError, CONFIG_VERSION};
pub use input::{
    data_for, Axis, AxisInfo, AxisValue, Data, DeviceId, DeviceInfo, DeviceSnapshot, RawSnapshot,
    Reading,
};

/// A pedal position from 0.0 (released) to 1.0 (fully pressed).
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Serialize)]
pub struct Unit(f32);

impl Unit {
    pub const ZERO: Unit = Unit(0.0);
    pub const ONE: Unit = Unit(1.0);

    /// Clamps into 0.0..=1.0. A non-finite input becomes 0.0.
    pub fn new(value: f32) -> Unit {
        if value.is_finite() {
            Unit(value.clamp(0.0, 1.0))
        } else {
            Unit::ZERO
        }
    }

    pub fn get(self) -> f32 {
        self.0
    }
}

/// A steering position from -1.0 (full left) to 1.0 (full right).
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Serialize)]
pub struct Steer(f32);

impl Steer {
    pub const CENTER: Steer = Steer(0.0);

    /// Clamps into -1.0..=1.0. A non-finite input becomes center.
    pub fn new(value: f32) -> Steer {
        if value.is_finite() {
            Steer(value.clamp(-1.0, 1.0))
        } else {
            Steer::CENTER
        }
    }

    pub fn get(self) -> f32 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_keeps_values_inside_the_range() {
        assert_eq!(Unit::new(0.46).get(), 0.46);
    }

    #[test]
    fn unit_clamps_values_outside_the_range() {
        assert_eq!(Unit::new(-0.2), Unit::ZERO);
        assert_eq!(Unit::new(1.7), Unit::ONE);
    }

    #[test]
    fn unit_treats_non_finite_input_as_released() {
        assert_eq!(Unit::new(f32::NAN), Unit::ZERO);
        assert_eq!(Unit::new(f32::INFINITY), Unit::ZERO);
    }

    #[test]
    fn steer_clamps_to_full_lock_on_each_side() {
        assert_eq!(Steer::new(-3.0).get(), -1.0);
        assert_eq!(Steer::new(3.0).get(), 1.0);
    }

    #[test]
    fn steer_treats_non_finite_input_as_center() {
        assert_eq!(Steer::new(f32::NAN), Steer::CENTER);
    }
}

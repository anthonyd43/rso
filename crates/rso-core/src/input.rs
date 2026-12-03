//! Raw game-controller readings, before any binding turns them into pedals or steering.

use crate::Unit;

/// One of the eight axis slots DirectInput reports for a game controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Axis {
    X,
    Y,
    Z,
    Rx,
    Ry,
    Rz,
    Slider0,
    Slider1,
}

impl Axis {
    pub const ALL: [Axis; 8] = [
        Axis::X,
        Axis::Y,
        Axis::Z,
        Axis::Rx,
        Axis::Ry,
        Axis::Rz,
        Axis::Slider0,
        Axis::Slider1,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Axis::X => "X",
            Axis::Y => "Y",
            Axis::Z => "Z",
            Axis::Rx => "Rx",
            Axis::Ry => "Ry",
            Axis::Rz => "Rz",
            Axis::Slider0 => "Slider0",
            Axis::Slider1 => "Slider1",
        }
    }
}

/// DirectInput instance GUID, as text.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeviceId(String);

impl DeviceId {
    pub fn new(guid: String) -> DeviceId {
        DeviceId(guid)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An axis a device has, with its name and range as the device reports them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AxisInfo {
    pub axis: Axis,
    pub name: String,
    pub min: i32,
    pub max: i32,
}

impl AxisInfo {
    /// Maps `raw` into 0..=1 over `min..max`. A device with `min == max` maps everything to 0.
    pub fn fraction(&self, raw: i32) -> Unit {
        if self.max == self.min {
            return Unit::ZERO;
        }
        let span = f64::from(self.max) - f64::from(self.min);
        Unit::new(((f64::from(raw) - f64::from(self.min)) / span) as f32)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub id: DeviceId,
    pub name: String,
    /// Only the axes the device has.
    pub axes: Vec<AxisInfo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AxisValue {
    pub axis: Axis,
    pub raw: i32,
}

/// A failed read is `Unavailable`, never zeros, so a caller cannot mistake it for a released pedal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reading {
    Live(Vec<AxisValue>),
    Unavailable { detail: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceSnapshot {
    pub device: DeviceId,
    pub reading: Reading,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawSnapshot {
    pub devices: Vec<DeviceSnapshot>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(min: i32, max: i32) -> AxisInfo {
        AxisInfo {
            axis: Axis::Y,
            name: "Y Axis".into(),
            min,
            max,
        }
    }

    #[test]
    fn fraction_maps_the_ends_and_middle_of_the_range() {
        let a = info(0, 65535);
        assert_eq!(a.fraction(0), Unit::ZERO);
        assert_eq!(a.fraction(65535), Unit::ONE);
        assert!((a.fraction(32767).get() - 0.5).abs() < 1e-3);
    }

    #[test]
    fn fraction_handles_a_range_that_starts_below_zero() {
        let a = info(-1000, 1000);
        assert!((a.fraction(0).get() - 0.5).abs() < 1e-6);
        assert_eq!(a.fraction(-1000), Unit::ZERO);
    }

    #[test]
    fn fraction_clamps_values_outside_the_range() {
        let a = info(100, 200);
        assert_eq!(a.fraction(50), Unit::ZERO);
        assert_eq!(a.fraction(500), Unit::ONE);
    }

    #[test]
    fn fraction_of_an_empty_range_is_zero() {
        assert_eq!(info(7, 7).fraction(7), Unit::ZERO);
        assert_eq!(info(7, 7).fraction(100), Unit::ZERO);
    }

    #[test]
    fn fraction_survives_the_widest_possible_range() {
        let a = info(i32::MIN, i32::MAX);
        assert!((a.fraction(0).get() - 0.5).abs() < 1e-3);
    }

    #[test]
    fn axis_all_lists_each_slot_once_with_a_distinct_label() {
        let mut labels: Vec<_> = Axis::ALL.iter().map(|a| a.label()).collect();
        labels.sort();
        labels.dedup();
        assert_eq!(labels.len(), 8);
    }
}

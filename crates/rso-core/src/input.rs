//! Raw game-controller readings, before any binding turns them into pedals or steering.

use serde::{Deserialize, Serialize};

use crate::Unit;

/// One of the eight axis slots DirectInput reports for a game controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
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
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AxisInfo {
    pub axis: Axis,
    pub name: String,
    pub min: i32,
    pub max: i32,
}

impl AxisInfo {
    /// The distance from one end of the range to the other.
    pub fn span(&self) -> f64 {
        f64::from(self.max) - f64::from(self.min)
    }

    /// Where the axis sits before its device has sent a report: the middle of its range, rounded down.
    pub fn midpoint(&self) -> i32 {
        let half = (i64::from(self.max) - i64::from(self.min)) / 2;
        (i64::from(self.min) + half) as i32
    }

    /// Maps `raw` into 0..=1 over `min..max`. A device with `min == max` maps everything to 0.
    pub fn fraction(&self, raw: i32) -> Unit {
        if self.max == self.min {
            return Unit::ZERO;
        }
        let span = f64::from(self.max) - f64::from(self.min);
        Unit::new(((f64::from(raw) - f64::from(self.min)) / span) as f32)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeviceInfo {
    pub id: DeviceId,
    pub name: String,
    /// Only the axes the device has.
    pub axes: Vec<AxisInfo>,
}

impl DeviceInfo {
    pub fn axis(&self, axis: Axis) -> Option<&AxisInfo> {
        self.axes.iter().find(|a| a.axis == axis)
    }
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

/// What a snapshot says about one device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Data<'a> {
    /// The snapshot has no entry for the device.
    Missing,
    /// The read failed.
    Unavailable(&'a str),
    /// The device has not sent its first report: every axis sits at the middle of its own range.
    /// Those values are a placeholder, not data.
    NoData,
    Live(&'a [AxisValue]),
}

/// The one place that decides whether a device's readings are data. Bindings, assignment and the
/// device list all go through it.
///
/// Limit: a device whose axes all really are at their midpoints reads as `NoData`. That is
/// indistinguishable from a silent device until something moves.
pub fn data_for<'a>(device: &DeviceInfo, raw: &'a RawSnapshot) -> Data<'a> {
    let Some(snapshot) = raw.devices.iter().find(|s| s.device == device.id) else {
        return Data::Missing;
    };
    match &snapshot.reading {
        Reading::Unavailable { detail } => Data::Unavailable(detail),
        Reading::Live(values) => {
            let all_at_midpoint = values
                .iter()
                .all(|v| device.axis(v.axis).is_some_and(|a| a.midpoint() == v.raw));
            if all_at_midpoint {
                Data::NoData
            } else {
                Data::Live(values)
            }
        }
    }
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

    fn device(id: &str, axes: &[(Axis, i32, i32)]) -> DeviceInfo {
        DeviceInfo {
            id: DeviceId::new(id.into()),
            name: "Wheel".into(),
            axes: axes
                .iter()
                .map(|&(axis, min, max)| AxisInfo {
                    axis,
                    name: axis.label().into(),
                    min,
                    max,
                })
                .collect(),
        }
    }

    fn snapshot(id: &str, reading: Reading) -> RawSnapshot {
        RawSnapshot {
            devices: vec![DeviceSnapshot {
                device: DeviceId::new(id.into()),
                reading,
            }],
        }
    }

    fn live(values: &[(Axis, i32)]) -> Reading {
        Reading::Live(
            values
                .iter()
                .map(|&(axis, raw)| AxisValue { axis, raw })
                .collect(),
        )
    }

    #[test]
    fn midpoint_of_the_directinput_range_is_32767() {
        assert_eq!(info(0, 65535).midpoint(), 32767);
    }

    #[test]
    fn midpoint_of_a_signed_range_is_zero() {
        assert_eq!(info(-1000, 1000).midpoint(), 0);
        assert_eq!(info(i32::MIN, i32::MAX).midpoint(), -1);
    }

    #[test]
    fn every_axis_at_its_midpoint_is_no_data() {
        let d = device("A", &[(Axis::X, 0, 65535), (Axis::Y, 0, 65535)]);
        let raw = snapshot("A", live(&[(Axis::X, 32767), (Axis::Y, 32767)]));
        assert_eq!(data_for(&d, &raw), Data::NoData);
    }

    #[test]
    fn midpoint_is_judged_against_each_axis_own_range() {
        let d = device("A", &[(Axis::X, 0, 65535), (Axis::Y, -100, 100)]);
        let placeholder = snapshot("A", live(&[(Axis::X, 32767), (Axis::Y, 0)]));
        assert_eq!(data_for(&d, &placeholder), Data::NoData);
        let moved = snapshot("A", live(&[(Axis::X, 32767), (Axis::Y, 32767)]));
        assert!(matches!(data_for(&d, &moved), Data::Live(_)));
    }

    #[test]
    fn one_axis_off_the_midpoint_makes_the_reading_data() {
        let d = device("A", &[(Axis::X, 0, 65535), (Axis::Y, 0, 65535)]);
        let raw = snapshot("A", live(&[(Axis::X, 32767), (Axis::Y, 65535)]));
        assert!(matches!(data_for(&d, &raw), Data::Live(_)));
    }

    #[test]
    fn a_failed_read_is_unavailable_and_a_missing_entry_is_missing() {
        let d = device("A", &[(Axis::X, 0, 65535)]);
        let failed = snapshot(
            "A",
            Reading::Unavailable {
                detail: "unplugged".into(),
            },
        );
        assert_eq!(data_for(&d, &failed), Data::Unavailable("unplugged"));
        assert_eq!(data_for(&d, &RawSnapshot::default()), Data::Missing);
    }

    #[test]
    fn axis_all_lists_each_slot_once_with_a_distinct_label() {
        let mut labels: Vec<_> = Axis::ALL.iter().map(|a| a.label()).collect();
        labels.sort();
        labels.dedup();
        assert_eq!(labels.len(), 8);
    }
}

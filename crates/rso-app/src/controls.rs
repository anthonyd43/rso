//! What the UI is told about the controls: the devices, the bindings, and any assignment in
//! progress. The input thread builds it, and every change is sent as a `controls` event.

use rso_core::{
    data_for, AxisInfo, CaptureStatus, Control, ControlBindings, Data, DeviceInfo, RawSnapshot,
};
use serde::Serialize;

use crate::config_store::ConfigHealth;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlsState {
    /// Counts changes. A listener that asked for the state and also receives events keeps
    /// whichever has the higher number.
    pub revision: u64,
    pub backend: BackendView,
    pub devices: Vec<DeviceView>,
    pub bindings: ControlBindings,
    pub capture: CaptureStatus,
    pub last_capture: CaptureResult,
    pub config: ConfigHealth,
}

impl ControlsState {
    /// The state before the input thread has opened its backend.
    pub fn starting() -> ControlsState {
        ControlsState {
            revision: 0,
            backend: BackendView::Starting,
            devices: Vec::new(),
            bindings: ControlBindings::default(),
            capture: CaptureStatus::Idle,
            last_capture: CaptureResult::None,
            config: ConfigHealth::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BackendView {
    Starting,
    DirectInput,
    Simulated,
    /// The backend could not be opened at all.
    Unavailable {
        detail: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub axes: Vec<AxisInfo>,
    pub data: DeviceData,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeviceData {
    Live,
    /// The device has not sent its first report. Its axes read the placeholder midpoint.
    NoData,
    Unavailable {
        detail: String,
    },
}

/// How the last assignment ended, until the next one starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CaptureResult {
    None,
    Bound {
        control: Control,
        /// Other controls that had the same axis and were cleared.
        replaced: Vec<Control>,
    },
    TimedOut {
        control: Control,
    },
}

impl DeviceView {
    pub fn new(device: &DeviceInfo, raw: &RawSnapshot) -> DeviceView {
        let data = match data_for(device, raw) {
            Data::Live(_) => DeviceData::Live,
            Data::NoData => DeviceData::NoData,
            Data::Unavailable(detail) => DeviceData::Unavailable {
                detail: detail.to_string(),
            },
            Data::Missing => DeviceData::Unavailable {
                detail: "no reading".to_string(),
            },
        };
        DeviceView {
            id: device.id.as_str().to_string(),
            name: device.name.clone(),
            axes: device.axes.clone(),
            data,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_serializes_with_camel_case_fields_and_kind_tags() {
        let json = serde_json::to_value(ControlsState::starting()).unwrap();
        assert_eq!(json["backend"], serde_json::json!({ "kind": "starting" }));
        assert_eq!(json["capture"], serde_json::json!({ "kind": "idle" }));
        assert_eq!(json["lastCapture"], serde_json::json!({ "kind": "none" }));
        assert_eq!(json["bindings"]["steeringRangeDeg"], 900);
        assert_eq!(json["bindings"]["throttle"], serde_json::Value::Null);
        assert_eq!(json["config"]["setAside"], serde_json::Value::Null);
    }

    #[test]
    fn a_capture_in_progress_names_its_control() {
        let waiting = CaptureStatus::Waiting {
            control: Control::Clutch,
        };
        assert_eq!(
            serde_json::to_value(waiting).unwrap(),
            serde_json::json!({ "kind": "waiting", "control": "clutch" })
        );
        let bound = CaptureResult::Bound {
            control: Control::Brake,
            replaced: vec![Control::Throttle],
        };
        assert_eq!(
            serde_json::to_value(bound).unwrap(),
            serde_json::json!({ "kind": "bound", "control": "brake", "replaced": ["throttle"] })
        );
    }
}

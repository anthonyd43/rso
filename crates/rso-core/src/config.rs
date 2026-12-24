//! What RSO saves between runs. Unit 4 adds presets and the rest; this is the bindings part.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::bindings::{ControlBindings, MAX_STEERING_RANGE_DEG, MIN_STEERING_RANGE_DEG};

pub const CONFIG_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub version: u32,
    #[serde(default)]
    pub bindings: ControlBindings,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            version: CONFIG_VERSION,
            bindings: ControlBindings::default(),
        }
    }
}

/// Why a config file could not be used. The caller keeps the file aside and starts from defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    NotJson(String),
    UnsupportedVersion(u32),
    SteeringRangeOutOfBounds(u16),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::NotJson(detail) => write!(f, "not a valid RSO config: {detail}"),
            ConfigError::UnsupportedVersion(found) => {
                write!(f, "config version {found}, this RSO reads version {CONFIG_VERSION}")
            }
            ConfigError::SteeringRangeOutOfBounds(degrees) => write!(
                f,
                "steering range {degrees} is outside {MIN_STEERING_RANGE_DEG} to {MAX_STEERING_RANGE_DEG} degrees"
            ),
        }
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    pub fn from_json(text: &str) -> Result<Config, ConfigError> {
        let config: Config =
            serde_json::from_str(text).map_err(|e| ConfigError::NotJson(e.to_string()))?;
        if config.version != CONFIG_VERSION {
            return Err(ConfigError::UnsupportedVersion(config.version));
        }
        let degrees = config.bindings.steering_range_deg;
        if !(MIN_STEERING_RANGE_DEG..=MAX_STEERING_RANGE_DEG).contains(&degrees) {
            return Err(ConfigError::SteeringRangeOutOfBounds(degrees));
        }
        Ok(config)
    }

    pub fn to_json(&self) -> String {
        // Plain data with string keys cannot fail to serialize.
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::{Assignment, AxisRef, Pedal, PedalBinding, SteeringBinding};
    use crate::input::{Axis, DeviceId};

    fn axis(axis: Axis) -> AxisRef {
        AxisRef {
            device: DeviceId::new("0A1B-DEVICE".into()),
            axis,
        }
    }

    fn populated() -> Config {
        let mut config = Config::default();
        config.bindings.assign(Assignment::Pedal(
            Pedal::Throttle,
            PedalBinding {
                source: axis(Axis::Y),
                released: 65535,
                pressed: 0,
            },
        ));
        config
            .bindings
            .assign(Assignment::Steering(SteeringBinding {
                source: axis(Axis::X),
                full_left: 65535,
                full_right: 0,
            }));
        config.bindings.steering_range_deg = 1080;
        config
    }

    #[test]
    fn a_saved_config_loads_back_identical() {
        let config = populated();
        assert_eq!(Config::from_json(&config.to_json()), Ok(config));
    }

    #[test]
    fn the_default_config_round_trips() {
        let config = Config::default();
        assert_eq!(Config::from_json(&config.to_json()), Ok(config));
    }

    #[test]
    fn the_file_uses_readable_camel_case_keys() {
        let json = populated().to_json();
        assert!(json.contains("\"steeringRangeDeg\": 1080"), "{json}");
        assert!(json.contains("\"fullLeft\": 65535"), "{json}");
        assert!(json.contains("\"axis\": \"y\""), "{json}");
    }

    #[test]
    fn a_file_with_only_a_version_gets_default_bindings() {
        let config = Config::from_json(r#"{"version":1}"#).unwrap();
        assert_eq!(config, Config::default());
    }

    #[test]
    fn fields_a_later_version_of_rso_adds_to_a_known_version_are_ignored() {
        let config =
            Config::from_json(r#"{"version":1,"presets":[],"bindings":{"throttle":null}}"#);
        assert_eq!(config, Ok(Config::default()));
    }

    #[test]
    fn garbage_is_not_a_config() {
        assert!(matches!(
            Config::from_json("not json {"),
            Err(ConfigError::NotJson(_))
        ));
        assert!(matches!(
            Config::from_json(""),
            Err(ConfigError::NotJson(_))
        ));
        assert!(matches!(
            Config::from_json("[]"),
            Err(ConfigError::NotJson(_))
        ));
    }

    #[test]
    fn a_binding_to_an_axis_that_does_not_exist_is_rejected() {
        let text = r#"{"version":1,"bindings":{"throttle":{"source":{"device":"A","axis":"w"},"released":1,"pressed":0}}}"#;
        assert!(matches!(
            Config::from_json(text),
            Err(ConfigError::NotJson(_))
        ));
    }

    #[test]
    fn another_version_is_refused_rather_than_guessed_at() {
        assert_eq!(
            Config::from_json(r#"{"version":2}"#),
            Err(ConfigError::UnsupportedVersion(2))
        );
        assert_eq!(
            Config::from_json(r#"{"version":0}"#),
            Err(ConfigError::UnsupportedVersion(0))
        );
    }

    #[test]
    fn a_steering_range_outside_the_allowed_bounds_is_refused() {
        assert_eq!(
            Config::from_json(r#"{"version":1,"bindings":{"steeringRangeDeg":0}}"#),
            Err(ConfigError::SteeringRangeOutOfBounds(0))
        );
    }
}

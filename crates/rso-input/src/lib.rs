//! Reads game controllers without touching the game. Read-only, non-exclusive, background.
//!
//! Everything Win32 lives in the private `directinput` module. The public surface is
//! `rso-core` types plus [`OpenError`].

mod directinput;

use std::fmt;

use rso_core::{DeviceInfo, RawSnapshot};

pub use directinput::DirectInputBackend;

pub trait InputBackend {
    fn devices(&self) -> Vec<DeviceInfo>;
    fn poll(&mut self) -> RawSnapshot;
}

/// Why a backend could not be opened at all. A single device failing is reported per device instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenError {
    pub step: &'static str,
    pub detail: String,
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.step, self.detail)
    }
}

impl std::error::Error for OpenError {}

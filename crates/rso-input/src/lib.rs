//! Reads game controllers without touching the game. Read-only, non-exclusive, background.
//!
//! Everything Win32 lives in the private `directinput` module. The public surface is
//! `rso-core` types plus [`OpenError`]. [`SimulatedBackend`] is a scripted test double that
//! touches no Win32 at all.

mod directinput;
pub mod simulated;

use std::fmt;

use rso_core::{DeviceInfo, RawSnapshot};

pub use directinput::DirectInputBackend;
pub use simulated::SimulatedBackend;

/// A backend belongs to the thread that created it: create it, `poll` it and `refresh` it there.
pub trait InputBackend {
    /// The devices as of the last open or `refresh`.
    fn devices(&self) -> Vec<DeviceInfo>;
    fn poll(&mut self) -> RawSnapshot;
    /// Looks for controllers plugged in or removed since the last call. Returns whether the set
    /// of devices changed, in which case `devices` has the new list. Cheap enough to call about
    /// once a second.
    fn refresh(&mut self) -> bool;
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

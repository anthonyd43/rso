//! The whole path without a window: simulated device, press-to-assign, then resolved values.
//! Time is stepped by hand, so this is the same scenario the real-app check drives by clicking.

use std::time::Duration;

use rso_core::{resolve, step, Capture, CaptureOutcome, Control, ControlBindings, DeviceInfo};
use rso_input::simulated::{QUIET, SEGMENT, WARMUP};
use rso_input::{InputBackend, SimulatedBackend};

const TICK: Duration = Duration::from_millis(8);

/// Presses Assign for `control` at `press_at` and runs the capture until it binds or `give_up`.
fn assign(
    backend: &SimulatedBackend,
    devices: &[DeviceInfo],
    bindings: &mut ControlBindings,
    control: Control,
    press_at: Duration,
    give_up: Duration,
) -> Vec<Control> {
    let mut capture = Capture::start(control);
    let mut at = press_at;
    while at < give_up {
        let (next, outcome) = step(capture, devices, &backend.poll_at(at));
        capture = next;
        if let CaptureOutcome::Bound(assignment) = outcome {
            return bindings.assign(assignment);
        }
        at += TICK;
    }
    panic!("{control:?} was never bound");
}

fn segment_start(index: u32) -> Duration {
    WARMUP + SEGMENT * index
}

#[test]
fn pressing_assign_in_each_quiet_gap_binds_the_axis_that_moves_next() {
    let backend = SimulatedBackend::new();
    let devices = backend.devices();
    let mut bindings = ControlBindings::default();

    let plan = [
        (Control::Throttle, 0),
        (Control::Brake, 1),
        (Control::Clutch, 2),
        (Control::Steering, 3),
    ];
    for (control, segment) in plan {
        // Pressed one second into the quiet gap before the segment's excursion.
        let press_at = segment_start(segment) + Duration::from_secs(1);
        let give_up = segment_start(segment + 1);
        let cleared = assign(
            &backend,
            &devices,
            &mut bindings,
            control,
            press_at,
            give_up,
        );
        assert!(cleared.is_empty(), "{control:?} cleared {cleared:?}");
    }

    let source = |control| bindings.source(control).map(|s| s.axis.label());
    assert_eq!(source(Control::Throttle), Some("Y"));
    assert_eq!(source(Control::Brake), Some("Rz"));
    assert_eq!(source(Control::Clutch), Some("Slider1"));
    assert_eq!(source(Control::Steering), Some("X"));
    let throttle = bindings.throttle.as_ref().unwrap();
    assert_eq!((throttle.released, throttle.pressed), (65535, 0));
    // The wheel moved toward 0 in the left segment, so 0 is full left.
    let steering = bindings.steering.as_ref().unwrap();
    assert_eq!((steering.full_left, steering.full_right), (0, 65535));

    // Replay the next cycle: each control rises alone, pedals from 0 to 1, the wheel to -1 and +1.
    let next_cycle = segment_start(5);
    let hold = |segment: u32| next_cycle + SEGMENT * segment + QUIET + Duration::from_millis(1000);
    let sample_at = |at| resolve(&bindings, &devices, &backend.poll_at(at), 0);

    let rest = sample_at(next_cycle);
    assert_eq!(rest.throttle.map(|u| u.get()), Some(0.0));
    assert_eq!(rest.brake.map(|u| u.get()), Some(0.0));
    assert_eq!(rest.clutch.map(|u| u.get()), Some(0.0));
    assert!(rest.steering.unwrap().get().abs() < 1e-3);

    assert_eq!(sample_at(hold(0)).throttle.map(|u| u.get()), Some(1.0));
    assert_eq!(sample_at(hold(0)).brake.map(|u| u.get()), Some(0.0));
    assert_eq!(sample_at(hold(1)).brake.map(|u| u.get()), Some(1.0));
    assert_eq!(sample_at(hold(2)).clutch.map(|u| u.get()), Some(1.0));
    assert_eq!(sample_at(hold(3)).steering.map(|s| s.get()), Some(-1.0));
    assert_eq!(sample_at(hold(4)).steering.map(|s| s.get()), Some(1.0));
}

#[test]
fn the_warmup_resolves_to_no_values_even_with_every_control_bound() {
    let backend = SimulatedBackend::new();
    let devices = backend.devices();
    let mut bindings = ControlBindings::default();
    for (control, segment) in [(Control::Throttle, 0), (Control::Brake, 1)] {
        assign(
            &backend,
            &devices,
            &mut bindings,
            control,
            segment_start(segment) + Duration::from_secs(1),
            segment_start(segment + 1),
        );
    }
    let during_warmup = resolve(
        &bindings,
        &devices,
        &backend.poll_at(Duration::from_millis(500)),
        0,
    );
    assert_eq!(during_warmup.throttle, None);
    assert_eq!(during_warmup.brake, None);
}

#[test]
fn pressing_assign_during_the_warmup_still_binds_the_right_axis() {
    // The device is silent when Assign is pressed. The baseline waits for its first report.
    let backend = SimulatedBackend::new();
    let devices = backend.devices();
    let mut bindings = ControlBindings::default();
    assign(
        &backend,
        &devices,
        &mut bindings,
        Control::Throttle,
        Duration::from_millis(100),
        segment_start(1),
    );
    let binding = bindings.throttle.unwrap();
    assert_eq!((binding.released, binding.pressed), (65535, 0));
}

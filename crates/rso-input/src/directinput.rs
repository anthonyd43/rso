//! The only module that touches Win32. Devices are opened non-exclusive and background,
//! and only ever read.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};

use rso_core::{
    Axis, AxisInfo, AxisValue, DeviceId, DeviceInfo, DeviceSnapshot, RawSnapshot, Reading,
};
use windows::core::{Interface, BOOL, GUID, PCWSTR};
use windows::Win32::Devices::HumanInterfaceDevice::{
    DirectInput8Create, GUID_RxAxis, GUID_RyAxis, GUID_RzAxis, GUID_Slider, GUID_XAxis, GUID_YAxis,
    GUID_ZAxis, IDirectInput8W, IDirectInputDevice8W, DI8DEVCLASS_GAMECTRL, DIDATAFORMAT,
    DIDEVICEINSTANCEW, DIDEVICEOBJECTINSTANCEW, DIDFT_ANYINSTANCE, DIDFT_AXIS, DIDF_ABSAXIS,
    DIEDFL_ATTACHEDONLY, DIENUM_CONTINUE, DIERR_INPUTLOST, DIERR_NOTACQUIRED, DIERR_NOTFOUND,
    DIERR_OBJECTNOTFOUND, DIOBJECTDATAFORMAT, DIPH_BYOFFSET, DIPROPHEADER, DIPROPRANGE,
    DIRECTINPUT_VERSION, DISCL_BACKGROUND, DISCL_NONEXCLUSIVE,
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW,
    RegisterClassW, UnregisterClassW, MSG, PM_REMOVE, WINDOW_EX_STYLE, WNDCLASSW, WS_OVERLAPPED,
};

use crate::{InputBackend, OpenError};

/// Not exported by the `windows` crate.
const DIDFT_OPTIONAL: u32 = 0x8000_0000;
/// `DIPROP_RANGE` is the integer 4 passed in a pointer slot, not a pointer to a GUID.
const DIPROP_RANGE_ID: usize = 4;
const STATE_BYTES: u32 = 32;

/// One 4-byte LONG per axis slot, in `Axis::ALL` order.
type State = [i32; 8];

pub struct DirectInputBackend {
    // Field order is drop order: devices, then DirectInput, then the window they were bound to.
    devices: Vec<OpenDevice>,
    direct_input: IDirectInput8W,
    window: HiddenWindow,
}

struct OpenDevice {
    info: DeviceInfo,
    link: Result<Linked, String>,
}

struct Linked {
    device: IDirectInputDevice8W,
    /// Slot indexes into `State` the device really has.
    slots: Vec<(Axis, usize)>,
}

impl DirectInputBackend {
    pub fn open() -> Result<Self, OpenError> {
        let window = HiddenWindow::create().map_err(|detail| OpenError {
            step: "create hidden window",
            detail,
        })?;
        let direct_input = create_direct_input().map_err(|e| OpenError {
            step: "DirectInput8Create",
            detail: describe(&e),
        })?;
        let instances = enumerate_game_controllers(&direct_input).map_err(|e| OpenError {
            step: "enumerate game controllers",
            detail: describe(&e),
        })?;
        let devices = instances
            .iter()
            .map(|instance| open_device(&direct_input, instance, window.hwnd))
            .collect();
        Ok(DirectInputBackend {
            devices,
            direct_input,
            window,
        })
    }
}

impl InputBackend for DirectInputBackend {
    fn devices(&self) -> Vec<DeviceInfo> {
        self.devices.iter().map(|d| d.info.clone()).collect()
    }

    fn poll(&mut self) -> RawSnapshot {
        drain_messages();
        RawSnapshot {
            devices: self
                .devices
                .iter()
                .map(|d| DeviceSnapshot {
                    device: d.info.id.clone(),
                    reading: d.read(),
                })
                .collect(),
        }
    }

    /// Enumerates again. Devices that are still attached keep their open handle, new ones are
    /// opened and removed ones are released. A failed enumeration reports no change.
    fn refresh(&mut self) -> bool {
        let Ok(instances) = enumerate_game_controllers(&self.direct_input) else {
            return false;
        };
        let present: Vec<String> = instances
            .iter()
            .map(|instance| guid_text(&instance.guidInstance))
            .collect();
        let current: Vec<&str> = self.devices.iter().map(|d| d.info.id.as_str()).collect();
        if !device_sets_differ(&current, &present) {
            return false;
        }
        let mut previous = std::mem::take(&mut self.devices);
        self.devices = instances
            .iter()
            .zip(&present)
            .map(
                |(instance, id)| match previous.iter().position(|d| d.info.id.as_str() == id) {
                    Some(at) => previous.swap_remove(at),
                    None => open_device(&self.direct_input, instance, self.window.hwnd),
                },
            )
            .collect();
        true
    }
}

/// Whether two lists of device ids hold different devices, ignoring order.
fn device_sets_differ(current: &[&str], present: &[String]) -> bool {
    let mut a: Vec<&str> = current.to_vec();
    let mut b: Vec<&str> = present.iter().map(String::as_str).collect();
    a.sort_unstable();
    b.sort_unstable();
    a != b
}

impl OpenDevice {
    fn read(&self) -> Reading {
        let linked = match &self.link {
            Ok(linked) => linked,
            Err(detail) => {
                return Reading::Unavailable {
                    detail: detail.clone(),
                }
            }
        };
        match linked.read_state() {
            Ok(state) => Reading::Live(
                linked
                    .slots
                    .iter()
                    .map(|&(axis, slot)| AxisValue {
                        axis,
                        raw: state[slot],
                    })
                    .collect(),
            ),
            Err(detail) => Reading::Unavailable { detail },
        }
    }
}

impl Linked {
    /// Reads once. If the device was lost or never acquired, acquires once and reads once more.
    fn read_state(&self) -> Result<State, String> {
        match self.try_read() {
            Ok(state) => Ok(state),
            Err(e) if e.code() == DIERR_INPUTLOST || e.code() == DIERR_NOTACQUIRED => {
                unsafe { self.device.Acquire() }
                    .map_err(|a| format!("Acquire after {}: {}", describe(&e), describe(&a)))?;
                self.try_read()
                    .map_err(|r| format!("read after Acquire: {}", describe(&r)))
            }
            Err(e) => Err(format!("read: {}", describe(&e))),
        }
    }

    fn try_read(&self) -> windows::core::Result<State> {
        let mut state: State = [0; 8];
        unsafe {
            self.device.Poll()?;
            self.device
                .GetDeviceState(STATE_BYTES, state.as_mut_ptr().cast::<c_void>())?;
        }
        Ok(state)
    }
}

fn describe(e: &windows::core::Error) -> String {
    format!("HRESULT 0x{:08X} {}", e.code().0 as u32, e.message())
}

fn create_direct_input() -> windows::core::Result<IDirectInput8W> {
    let module = unsafe { GetModuleHandleW(PCWSTR::null())? };
    let mut raw: *mut c_void = std::ptr::null_mut();
    unsafe {
        DirectInput8Create(
            HINSTANCE(module.0),
            DIRECTINPUT_VERSION,
            &IDirectInput8W::IID,
            &mut raw,
            None::<&windows::core::IUnknown>,
        )?;
        Ok(IDirectInput8W::from_raw(raw))
    }
}

fn enumerate_game_controllers(
    direct_input: &IDirectInput8W,
) -> windows::core::Result<Vec<DIDEVICEINSTANCEW>> {
    unsafe extern "system" fn collect(
        instance: *mut DIDEVICEINSTANCEW,
        context: *mut c_void,
    ) -> BOOL {
        let found = unsafe { &mut *context.cast::<Vec<DIDEVICEINSTANCEW>>() };
        found.push(unsafe { *instance });
        BOOL(DIENUM_CONTINUE as i32)
    }

    let mut found: Vec<DIDEVICEINSTANCEW> = Vec::new();
    unsafe {
        direct_input.EnumDevices(
            DI8DEVCLASS_GAMECTRL,
            Some(collect),
            (&mut found as *mut Vec<DIDEVICEINSTANCEW>).cast::<c_void>(),
            DIEDFL_ATTACHEDONLY,
        )?;
    }
    Ok(found)
}

fn open_device(
    direct_input: &IDirectInput8W,
    instance: &DIDEVICEINSTANCEW,
    hwnd: HWND,
) -> OpenDevice {
    let mut info = DeviceInfo {
        id: DeviceId::new(guid_text(&instance.guidInstance)),
        name: wide_to_string(&instance.tszInstanceName),
        axes: Vec::new(),
    };
    let link = bind_device(direct_input, instance, hwnd).map(|(linked, axes)| {
        info.axes = axes;
        linked
    });
    OpenDevice { info, link }
}

fn bind_device(
    direct_input: &IDirectInput8W,
    instance: &DIDEVICEINSTANCEW,
    hwnd: HWND,
) -> Result<(Linked, Vec<AxisInfo>), String> {
    let step = |what: &str, e: windows::core::Error| format!("{what}: {}", describe(&e));

    let mut device: Option<IDirectInputDevice8W> = None;
    unsafe {
        direct_input.CreateDevice(
            &instance.guidInstance,
            &mut device,
            None::<&windows::core::IUnknown>,
        )
    }
    .map_err(|e| step("CreateDevice", e))?;
    let device = device.ok_or_else(|| "CreateDevice returned no device".to_string())?;

    set_axis_data_format(&device).map_err(|e| step("SetDataFormat", e))?;
    unsafe { device.SetCooperativeLevel(hwnd, DISCL_NONEXCLUSIVE | DISCL_BACKGROUND) }
        .map_err(|e| step("SetCooperativeLevel", e))?;

    let mut axes = Vec::new();
    let mut slots = Vec::new();
    for (slot, &axis) in Axis::ALL.iter().enumerate() {
        if let Some(info) = axis_info(&device, axis, slot).map_err(|e| step(axis.label(), e))? {
            axes.push(info);
            slots.push((axis, slot));
        }
    }

    // A failure here is not fatal: `poll` acquires again and reports what it finds.
    let _ = unsafe { device.Acquire() };
    Ok((Linked { device, slots }, axes))
}

/// `c_dfDIJoystick` is not exported, so describe the same eight absolute-axis slots by hand.
fn set_axis_data_format(device: &IDirectInputDevice8W) -> windows::core::Result<()> {
    let guids: [GUID; 8] = [
        GUID_XAxis,
        GUID_YAxis,
        GUID_ZAxis,
        GUID_RxAxis,
        GUID_RyAxis,
        GUID_RzAxis,
        GUID_Slider,
        GUID_Slider,
    ];
    let mut objects: Vec<DIOBJECTDATAFORMAT> = guids
        .iter()
        .enumerate()
        .map(|(slot, guid)| DIOBJECTDATAFORMAT {
            pguid: guid,
            dwOfs: (slot * 4) as u32,
            dwType: DIDFT_AXIS | DIDFT_ANYINSTANCE | DIDFT_OPTIONAL,
            dwFlags: 0,
        })
        .collect();
    let mut format = DIDATAFORMAT {
        dwSize: std::mem::size_of::<DIDATAFORMAT>() as u32,
        dwObjSize: std::mem::size_of::<DIOBJECTDATAFORMAT>() as u32,
        dwFlags: DIDF_ABSAXIS,
        dwDataSize: STATE_BYTES,
        dwNumObjs: objects.len() as u32,
        rgodf: objects.as_mut_ptr(),
    };
    unsafe { device.SetDataFormat(&mut format) }
}

/// `None` when the device has no object bound to this slot.
fn axis_info(
    device: &IDirectInputDevice8W,
    axis: Axis,
    slot: usize,
) -> windows::core::Result<Option<AxisInfo>> {
    let offset = (slot * 4) as u32;
    let mut object = DIDEVICEOBJECTINSTANCEW {
        dwSize: std::mem::size_of::<DIDEVICEOBJECTINSTANCEW>() as u32,
        ..Default::default()
    };
    match unsafe { device.GetObjectInfo(&mut object, offset, DIPH_BYOFFSET) } {
        Ok(()) => {}
        Err(e) if e.code() == DIERR_OBJECTNOTFOUND || e.code() == DIERR_NOTFOUND => {
            return Ok(None)
        }
        Err(e) => return Err(e),
    }

    let mut range = DIPROPRANGE {
        diph: DIPROPHEADER {
            dwSize: std::mem::size_of::<DIPROPRANGE>() as u32,
            dwHeaderSize: std::mem::size_of::<DIPROPHEADER>() as u32,
            dwObj: offset,
            dwHow: DIPH_BYOFFSET,
        },
        lMin: 0,
        lMax: 0,
    };
    unsafe { device.GetProperty(DIPROP_RANGE_ID as *const GUID, &mut range.diph)? };
    Ok(Some(AxisInfo {
        axis,
        name: wide_to_string(&object.tszName),
        min: range.lMin,
        max: range.lMax,
    }))
}

fn wide_to_string(wide: &[u16]) -> String {
    let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
}

fn guid_text(g: &GUID) -> String {
    format!(
        "{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7],
    )
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

/// Handles whatever is waiting for this thread's windows, without blocking.
/// The hidden window is top-level, so it receives every broadcast message. If its
/// thread never answered, any app that broadcasts and waits would stall on it.
fn drain_messages() {
    let mut message = MSG::default();
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&message);
        }
    }
}

/// DirectInput needs a top-level window of this process for its cooperative level.
/// The window is never shown. Its thread must keep calling `drain_messages`.
struct HiddenWindow {
    hwnd: HWND,
    class_name: Vec<u16>,
    instance: HINSTANCE,
}

impl HiddenWindow {
    fn create() -> Result<Self, String> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let class_name: Vec<u16> = format!(
            "RSO_InputHidden_{}_{}\0",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )
        .encode_utf16()
        .collect();

        let module = unsafe { GetModuleHandleW(PCWSTR::null()) }.map_err(|e| describe(&e))?;
        let instance = HINSTANCE(module.0);
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        if unsafe { RegisterClassW(&class) } == 0 {
            return Err(describe(&windows::core::Error::from_thread()));
        }
        let created = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_name.as_ptr()),
                PCWSTR(class_name.as_ptr()),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )
        };
        match created {
            Ok(hwnd) => Ok(HiddenWindow {
                hwnd,
                class_name,
                instance,
            }),
            Err(e) => {
                let _ = unsafe { UnregisterClassW(PCWSTR(class_name.as_ptr()), Some(instance)) };
                Err(describe(&e))
            }
        }
    }
}

impl Drop for HiddenWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            let _ = UnregisterClassW(PCWSTR(self.class_name.as_ptr()), Some(self.instance));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid_text_is_the_registry_form_without_braces() {
        let g = GUID::from_u128(0xa36d02e0_c9f3_11cf_bfc7_444553540000);
        assert_eq!(guid_text(&g), "A36D02E0-C9F3-11CF-BFC7-444553540000");
    }

    #[test]
    fn the_same_devices_in_another_order_are_not_a_change() {
        let present = vec!["B".to_string(), "A".to_string()];
        assert!(!device_sets_differ(&["A", "B"], &present));
    }

    #[test]
    fn a_device_added_or_removed_is_a_change() {
        let one = vec!["A".to_string()];
        assert!(device_sets_differ(&[], &one));
        assert!(device_sets_differ(&["A"], &[]));
        assert!(device_sets_differ(&["A"], &["B".to_string()]));
    }

    #[test]
    fn two_controllers_sharing_a_name_are_still_told_apart_by_id() {
        let present = vec!["X-8001".to_string(), "X-8002".to_string()];
        assert!(device_sets_differ(&["X-8001"], &present));
    }

    #[test]
    fn wide_to_string_stops_at_the_first_nul() {
        let wide: Vec<u16> = "Wheel\0junk".encode_utf16().collect();
        assert_eq!(wide_to_string(&wide), "Wheel");
    }
}

//! The Windows side of [`super`]: HID devices found through SetupAPI and
//! written with `WriteFile`.

use super::{Opener, Sink, family};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HIDD_ATTRIBUTES, HIDP_CAPS, HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetFeature, HidD_GetHidGuid,
    HidD_GetPreparsedData, HidP_GetCaps, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, WriteFile};
use windows::core::PCWSTR;

/// An open HID file.
struct File {
    h: HANDLE,
    out_len: usize,
}

// SAFETY: a Win32 file handle may be used from any thread.
unsafe impl Send for File {}

impl Drop for File {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and closed once.
        unsafe {
            let _ = CloseHandle(self.h);
        }
    }
}

impl Sink for File {
    fn output_len(&self) -> usize {
        self.out_len
    }

    fn write(&mut self, report: &[u8]) -> bool {
        let mut n = 0u32;
        // SAFETY: a synchronous write of a buffer that lives through the call.
        unsafe { WriteFile(self.h, Some(report), Some(&mut n), None).is_ok() && n as usize == report.len() }
    }
}

/// The HID devices of the system as (path, ids, output report length) for
/// the gamepad collections that take output reports.
fn devices(vid: u16, pid: u16) -> Vec<File> {
    let mut out = Vec::new();
    // SAFETY: SetupAPI enumeration with buffers sized as the calls ask for.
    unsafe {
        let guid = HidD_GetHidGuid();
        let Ok(set) = SetupDiGetClassDevsW(Some(&guid), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) else {
            return out;
        };
        let mut i = 0;
        loop {
            let mut data = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInterfaces(set, None, &guid, i, &mut data).is_err() {
                break;
            }
            i += 1;
            let mut need = 0u32;
            let _ = SetupDiGetDeviceInterfaceDetailW(set, &data, None, 0, Some(&mut need), None);
            if need == 0 {
                continue;
            }
            // u64 words keep the detail structure aligned.
            let mut buf = vec![0u64; (need as usize).div_ceil(8)];
            let detail = buf.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set, &data, Some(detail), need, None, None).is_err() {
                continue;
            }
            let path = PCWSTR((*detail).DevicePath.as_ptr());
            let Ok(h) = CreateFileW(
                path,
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            ) else {
                continue;
            };
            let mut attr = HIDD_ATTRIBUTES { Size: size_of::<HIDD_ATTRIBUTES>() as u32, ..Default::default() };
            let mine = HidD_GetAttributes(h, &mut attr) && attr.VendorID == vid && attr.ProductID == pid;
            let mut len = 0usize;
            if mine {
                let mut pre = PHIDP_PREPARSED_DATA::default();
                if HidD_GetPreparsedData(h, &mut pre) {
                    let mut caps = HIDP_CAPS::default();
                    // HIDP_STATUS_SUCCESS is 0x110000.
                    if HidP_GetCaps(pre, &mut caps).0 == 0x0011_0000 && caps.UsagePage == 1 && caps.Usage == 5 {
                        len = usize::from(caps.OutputReportByteLength);
                    }
                    let _ = HidD_FreePreparsedData(pre);
                }
            }
            if len == 0 {
                let _ = CloseHandle(h);
                continue;
            }
            // A pad on Bluetooth reports in its short mode until it is asked
            // for a feature report (DualShock 4: 0x02, DualSense: 0x05); the
            // answer is not used.
            if len == 78 {
                let mut f = [0u8; 64];
                f[0] = if vid == super::SONY && family(vid, pid) == Some(super::Family::Ds5) { 0x05 } else { 0x02 };
                let _ = HidD_GetFeature(h, f.as_mut_ptr().cast(), f.len() as u32);
            }
            out.push(File { h, out_len: len });
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    out
}

/// The opener of the system's HID devices.
pub fn opener() -> Opener {
    Box::new(|vid, pid, n| {
        let mut all = devices(vid, pid);
        (n < all.len()).then(|| Box::new(all.swap_remove(n)) as Box<dyn Sink>)
    })
}

/// The system's HID game controllers ([`super::Census`]): every HID device
/// interface is opened for a query only (no access asked, so a device
/// another program reads opens as well), its ids and top collection read;
/// a PlayStation pad that does not open at all is listed with the error,
/// its ids taken from the device path. Run off the reader's thread.
pub fn census() -> super::Census {
    let mut out = super::Census::default();
    // SAFETY: SetupAPI enumeration with buffers sized as the calls ask for;
    // every opened handle is closed.
    unsafe {
        let guid = HidD_GetHidGuid();
        if let Ok(set) = SetupDiGetClassDevsW(Some(&guid), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) {
            let mut i = 0;
            loop {
                let mut data = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
                if SetupDiEnumDeviceInterfaces(set, None, &guid, i, &mut data).is_err() {
                    break;
                }
                i += 1;
                let mut need = 0u32;
                let _ = SetupDiGetDeviceInterfaceDetailW(set, &data, None, 0, Some(&mut need), None);
                if need == 0 {
                    continue;
                }
                let mut buf = vec![0u64; (need as usize).div_ceil(8)];
                let detail = buf.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
                (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                if SetupDiGetDeviceInterfaceDetailW(set, &data, Some(detail), need, None, None).is_err() {
                    continue;
                }
                let path = PCWSTR((*detail).DevicePath.as_ptr());
                let text = path.to_string().unwrap_or_default();
                let from_path = super::ids_from_path(&text);
                let bluetooth = from_path.is_some_and(|p| p.2);
                match CreateFileW(path, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None) {
                    Ok(h) => {
                        let mut attr = HIDD_ATTRIBUTES { Size: size_of::<HIDD_ATTRIBUTES>() as u32, ..Default::default() };
                        let mut pad = false;
                        if HidD_GetAttributes(h, &mut attr) {
                            let mut pre = PHIDP_PREPARSED_DATA::default();
                            if HidD_GetPreparsedData(h, &mut pre) {
                                let mut caps = HIDP_CAPS::default();
                                // Generic desktop joystick (4) or gamepad (5).
                                pad = HidP_GetCaps(pre, &mut caps).0 == 0x0011_0000 && caps.UsagePage == 1 && matches!(caps.Usage, 4 | 5);
                                let _ = HidD_FreePreparsedData(pre);
                            }
                        }
                        let _ = CloseHandle(h);
                        if pad {
                            out.pads.push(super::HidPad { vid: attr.VendorID, pid: attr.ProductID, bluetooth, open_error: None });
                        }
                    }
                    Err(e) => {
                        if let Some((vid, pid, bt)) = from_path.filter(|p| family(p.0, p.1).is_some()) {
                            out.pads.push(super::HidPad { vid, pid, bluetooth: bt, open_error: Some((e.code().0 as u32) & 0xFFFF) });
                        }
                    }
                }
            }
            let _ = SetupDiDestroyDeviceInfoList(set);
        }
    }
    let root = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap_or_else(|| r"C:\Windows".into());
    let driver = root.join(r"System32\drivers\HidHide.sys");
    if driver.exists() {
        out.hider = Some(driver.display().to_string());
    }
    out
}

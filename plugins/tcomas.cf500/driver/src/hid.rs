//! Windows HID 图像接口（`MI_01`）的打开与写入。
//!
//! 只实现帧流需要的最小路径：枚举 HID 接口，按 VID/PID 与
//! UsagePage `0xFF06` / Usage `0x0002` 找到 1025 字节图像接口，
//! 用带超时的 overlapped `WriteFile` 写报告。

#[cfg(windows)]
mod imp {
    use std::mem::{size_of, zeroed};
    use std::ptr;
    use std::time::Duration;

    use gm_core::error::{Error, Result};
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
        SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
        SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
    };
    use windows_sys::Win32::Devices::HumanInterfaceDevice::{
        HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid, HidD_GetPreparsedData,
        HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS,
    };
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_IO_PENDING, ERROR_NO_MORE_ITEMS, GENERIC_READ,
        GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::{CancelIo, GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

    use crate::driver::{CF500_PID, CF500_VID};
    use crate::protocol::REPORT_LEN;
    use crate::transport::ReportTransport;

    const USAGE_PAGE: u16 = 0xFF06;
    const IMAGE_USAGE: u16 = 0x0002;

    pub struct WindowsHidTransport {
        handle: HANDLE,
        event: HANDLE,
    }

    // HANDLE 是内核句柄；所有调用都串行发生在驱动的 &mut self 上。
    unsafe impl Send for WindowsHidTransport {}

    impl Drop for WindowsHidTransport {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.event);
                CloseHandle(self.handle);
            }
        }
    }

    impl ReportTransport for WindowsHidTransport {
        fn write_report(&mut self, report: &[u8], timeout: Duration) -> Result<usize> {
            if report.len() != REPORT_LEN {
                return Err(Error::Transport(format!(
                    "unexpected HID report length {} (expected {REPORT_LEN})",
                    report.len()
                )));
            }
            let mut overlapped: OVERLAPPED = unsafe { zeroed() };
            overlapped.hEvent = self.event;
            let mut written: u32 = 0;
            let ok = unsafe {
                WriteFile(
                    self.handle,
                    report.as_ptr(),
                    report.len() as u32,
                    &mut written,
                    &mut overlapped,
                )
            };
            if ok == 0 {
                let err = unsafe { GetLastError() };
                if err != ERROR_IO_PENDING {
                    return Err(Error::Transport(format!(
                        "HID write failed (error {err})"
                    )));
                }
                let millis = timeout.as_millis().clamp(1, u32::MAX as u128) as u32;
                let wait = unsafe { WaitForSingleObject(self.event, millis) };
                if wait != WAIT_OBJECT_0 {
                    unsafe {
                        CancelIo(self.handle);
                    }
                    return Err(Error::Transport(format!(
                        "HID write timeout after {millis} ms: device may be stalled; replug USB"
                    )));
                }
                if unsafe {
                    GetOverlappedResult(self.handle, &overlapped, &mut written, 0)
                } == 0
                {
                    let err = unsafe { GetLastError() };
                    return Err(Error::Transport(format!(
                        "HID overlapped write failed (error {err})"
                    )));
                }
            }
            Ok(written as usize)
        }
    }

    /// 打开 CF500 的图像 HID 接口（UsagePage 0xFF06 / Usage 0x0002）。
    pub fn open_image_device() -> Result<Box<dyn ReportTransport>> {
        unsafe { find_and_open(CF500_VID, CF500_PID) }
            .map(|transport| Box::new(transport) as Box<dyn ReportTransport>)
    }

    unsafe fn find_and_open(vid: u16, pid: u16) -> Result<WindowsHidTransport> {
        let mut hid_guid: windows_sys::core::GUID = zeroed();
        HidD_GetHidGuid(&mut hid_guid);

        let info_set = SetupDiGetClassDevsW(
            &hid_guid,
            ptr::null(),
            ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        );
        if info_set == -1 {
            return Err(Error::Transport(format!(
                "SetupDiGetClassDevsW failed (error {})",
                GetLastError()
            )));
        }

        let mut index: u32 = 0;
        loop {
            let mut interface: SP_DEVICE_INTERFACE_DATA = zeroed();
            interface.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
            if SetupDiEnumDeviceInterfaces(
                info_set,
                ptr::null(),
                &hid_guid,
                index,
                &mut interface,
            ) == 0
            {
                let err = GetLastError();
                if err != ERROR_NO_MORE_ITEMS {
                    SetupDiDestroyDeviceInfoList(info_set);
                    return Err(Error::Transport(format!(
                        "SetupDiEnumDeviceInterfaces failed (error {err})"
                    )));
                }
                break;
            }
            index += 1;

            let mut required: u32 = 0;
            SetupDiGetDeviceInterfaceDetailW(
                info_set,
                &interface,
                ptr::null_mut(),
                0,
                &mut required,
                ptr::null_mut(),
            );
            if required == 0 {
                continue;
            }
            let words = (required as usize).div_ceil(size_of::<u64>());
            let mut buffer = vec![0u64; words];
            let detail = buffer.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(
                info_set,
                &interface,
                detail,
                (words * size_of::<u64>()) as u32,
                &mut required,
                ptr::null_mut(),
            ) == 0
            {
                continue;
            }

            let path_ptr = (*detail).DevicePath.as_ptr();
            let mut path = Vec::new();
            for i in 0..4096 {
                let ch = *path_ptr.add(i);
                if ch == 0 {
                    break;
                }
                path.push(ch);
            }
            if let Some(transport) = try_open(&path, vid, pid) {
                SetupDiDestroyDeviceInfoList(info_set);
                return Ok(transport);
            }
        }

        SetupDiDestroyDeviceInfoList(info_set);
        Err(Error::Transport(format!(
            "TCOMAS CF500 HID image interface not found ({vid:04X}:{pid:04X}, usage page {USAGE_PAGE:#06X}/{IMAGE_USAGE:#06X}); is the device connected and the official app closed?"
        )))
    }

    unsafe fn try_open(path: &[u16], vid: u16, pid: u16) -> Option<WindowsHidTransport> {
        let handle = CreateFileW(
            path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            ptr::null_mut(),
        );
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }

        let mut attributes: HIDD_ATTRIBUTES = zeroed();
        attributes.Size = size_of::<HIDD_ATTRIBUTES>() as u32;
        if !HidD_GetAttributes(handle, &mut attributes)
            || attributes.VendorID != vid
            || attributes.ProductID != pid
        {
            CloseHandle(handle);
            return None;
        }

        let mut preparsed: isize = 0;
        if !HidD_GetPreparsedData(handle, &mut preparsed) {
            CloseHandle(handle);
            return None;
        }
        let mut caps: HIDP_CAPS = zeroed();
        let status = HidP_GetCaps(preparsed, &mut caps);
        HidD_FreePreparsedData(preparsed);
        if status != HIDP_STATUS_SUCCESS
            || caps.UsagePage != USAGE_PAGE
            || caps.Usage != IMAGE_USAGE
            || caps.OutputReportByteLength as usize != REPORT_LEN
        {
            CloseHandle(handle);
            return None;
        }

        let event = CreateEventW(ptr::null(), 0, 0, ptr::null());
        if event.is_null() {
            CloseHandle(handle);
            return None;
        }
        Some(WindowsHidTransport { handle, event })
    }
}

#[cfg(windows)]
pub use imp::open_image_device;

#[cfg(not(windows))]
pub fn open_image_device() -> gm_core::error::Result<Box<dyn crate::transport::ReportTransport>> {
    Err(gm_core::error::Error::Transport(
        "TCOMAS CF500 使用 Windows HID 接口，当前平台不支持".into(),
    ))
}

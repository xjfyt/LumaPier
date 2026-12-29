//! A single temporary output on an already running RustDeskIddDriver device.
use std::{
    ffi::OsString,
    fs::File,
    mem::size_of_val,
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle},
    ptr::from_ref,
    sync::{Condvar, Mutex},
    time::Duration,
};
use windows::{
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::{
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_DevNode_PropertyW,
                CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW,
                CM_Get_Device_Interface_PropertyW, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW,
                CR_SUCCESS, MAX_DEVICE_ID_LEN,
            },
            Display::GUID_DEVINTERFACE_MONITOR,
            Properties::{
                DEVPKEY_Device_ContainerId, DEVPKEY_Device_HardwareIds, DEVPKEY_Device_InstanceId,
                DEVPROP_TYPE_GUID, DEVPROP_TYPE_STRING, DEVPROP_TYPE_STRING_LIST,
            },
        },
        Foundation::HANDLE,
        System::{Com::CoCreateGuid, IO::DeviceIoControl},
    },
    core::{GUID, PCWSTR},
};

// Driver ABI in libs/virtual_display/dylib/src/win10/Public.h. Use the last
// connector of the ten supported by the driver, away from its headless slot.
const INTERFACE: GUID = GUID::from_u128(0x781ef630_72b2_11d2_b852_00c04eaf5272);
const PLUG_IN: u32 = 0x0030_c004;
const PLUG_OUT: u32 = 0x0030_c008;
const CONNECTOR: u32 = 9;

#[repr(C)]
struct PlugIn {
    connector: u32,
    edid: u32,
    container: GUID,
}

pub(super) struct VirtualMonitor {
    device: File,
    container: GUID,
    _reservation: Reservation,
}

static RESERVED: Mutex<bool> = Mutex::new(false);
static RELEASED: Condvar = Condvar::new();

// Covers the interval from before opening the driver until after PLUG_OUT
// and the handle close. Neither system calls nor PnP waits hold this lock.
struct Reservation;

impl Reservation {
    fn acquire() -> Result<Self, String> {
        let mut busy = RESERVED.lock().unwrap_or_else(|e| e.into_inner());
        if *busy || super::shutting_down() {
            return Err("虚拟副屏正在使用或释放，请稍后重试".into());
        }
        *busy = true;
        Ok(Self)
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        *RESERVED.lock().unwrap_or_else(|e| e.into_inner()) = false;
        RELEASED.notify_one();
    }
}

pub(super) fn wait_for_release() {
    let busy = RESERVED.lock().unwrap_or_else(|e| e.into_inner());
    let (busy, _) = RELEASED
        .wait_timeout_while(busy, Duration::from_secs(3), |in_use| *in_use)
        .unwrap_or_else(|e| e.into_inner());
    if *busy {
        eprintln!("等待虚拟副屏释放超时，请检查 Windows 显示设置");
    }
}

pub(super) fn available() -> bool {
    driver_path().is_ok()
}

impl VirtualMonitor {
    pub(super) fn create() -> Result<Self, String> {
        let reservation = Reservation::acquire()?;
        let device = File::options()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(driver_path()?)
            .map_err(|_| "无法访问 RustDeskIddDriver，请检查驱动权限或占用情况")?;
        let container = unsafe { CoCreateGuid() }.map_err(|_| "无法分配虚拟副屏标识")?;
        let request = PlugIn {
            connector: CONNECTOR,
            // The driver's EDID-less profile prefers 1920 × 1080 at 60 Hz.
            edid: u32::MAX,
            container,
        };
        // An occupied connector fails PLUG_IN. Only a successful call can
        // acquire a lease and hence issue a subsequent PLUG_OUT.
        ioctl(&device, PLUG_IN, &request)
            .map_err(|_| "虚拟副屏端口已占用或驱动未就绪，请改选现有扩展屏")?;
        Ok(Self {
            device,
            container,
            _reservation: reservation,
        })
    }

    pub(super) fn is_ours(&self, monitor_path: &[u16; 128]) -> bool {
        monitor_container(monitor_path) == Some(self.container)
    }

    pub(super) fn present(&self) -> bool {
        interfaces(&GUID_DEVINTERFACE_MONITOR).is_ok_and(|paths| {
            strings(&paths).any(|path| monitor_container(path) == Some(self.container))
        })
    }
}

impl Drop for VirtualMonitor {
    fn drop(&mut self) {
        // PLUG_OUT only takes a connector number. Verify the live PnP device
        // first, even when the request was cancelled before PnP arrival.
        for attempt in 0..=10 {
            if attempt != 0 {
                std::thread::sleep(Duration::from_millis(100));
            }
            if self.present() {
                if let Err(err) = ioctl(&self.device, PLUG_OUT, &CONNECTOR) {
                    eprintln!("无法移除本次创建的虚拟副屏 ({:?})", err.code());
                }
                return;
            }
        }
        eprintln!("未能确认虚拟副屏仍属于本次连接，已跳过移除");
    }
}

fn ioctl<T>(device: &File, code: u32, request: &T) -> windows::core::Result<()> {
    let mut returned = 0;
    // Both input layouts (PlugIn and u32) are padding-free. The synchronous
    // request borrows the device and input buffer only until the call returns.
    unsafe {
        DeviceIoControl(
            HANDLE(device.as_raw_handle()),
            code,
            Some(from_ref(request).cast()),
            size_of_val(request) as u32,
            None,
            0,
            Some(&mut returned),
            None,
        )
    }
}

fn interfaces(class: &GUID) -> Result<Vec<u16>, String> {
    let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
    let mut len = 0;
    unsafe {
        if CM_Get_Device_Interface_List_SizeW(&mut len, class, None, flags) != CR_SUCCESS {
            return Err("无法查询显示设备列表".into());
        }
        let mut paths = vec![0; len as usize];
        if CM_Get_Device_Interface_ListW(class, None, &mut paths, flags) != CR_SUCCESS {
            return Err("显示设备列表已变化，请重新连接".into());
        }
        Ok(paths)
    }
}

// Keep the terminator for PCWSTR and stop at the first empty MULTI_SZ entry.
fn strings(list: &[u16]) -> impl Iterator<Item = &[u16]> {
    list.split_inclusive(|&ch| ch == 0)
        .take_while(|s| s.len() > 1 && s.last() == Some(&0))
}

fn driver_path() -> Result<OsString, String> {
    let paths = interfaces(&INTERFACE)?;
    let mut matching = strings(&paths).filter(|path| is_driver(path));
    let path = matching
        .next()
        .ok_or("未检测到已启用的 RustDeskIddDriver，请改选现有扩展屏")?;
    if matching.next().is_some() {
        return Err("检测到多个虚拟显示驱动实例，请改选现有扩展屏".into());
    }
    Ok(OsString::from_wide(&path[..path.len() - 1]))
}

fn device_node(path: &[u16]) -> Option<u32> {
    if path.first() == Some(&0) || !path.contains(&0) {
        return None;
    }
    let mut id = [0u16; MAX_DEVICE_ID_LEN as usize];
    let mut size = size_of_val(&id) as u32;
    let mut kind = Default::default();
    let mut node = 0;
    unsafe {
        if CM_Get_Device_Interface_PropertyW(
            PCWSTR(path.as_ptr()),
            &DEVPKEY_Device_InstanceId,
            &mut kind,
            Some(id.as_mut_ptr().cast()),
            &mut size,
            0,
        ) != CR_SUCCESS
            || kind != DEVPROP_TYPE_STRING
            || id[0] == 0
            || !id.contains(&0)
        {
            return None;
        }
        (CM_Locate_DevNodeW(&mut node, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) == CR_SUCCESS)
            .then_some(node)
    }
}

fn is_driver(path: &[u16]) -> bool {
    let Some(node) = device_node(path) else {
        return false;
    };
    let mut ids = [0u16; 512];
    let mut size = size_of_val(&ids) as u32;
    let mut kind = Default::default();
    let status = unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            &DEVPKEY_Device_HardwareIds,
            &mut kind,
            Some(ids.as_mut_ptr().cast()),
            &mut size,
            0,
        )
    };
    status == CR_SUCCESS && kind == DEVPROP_TYPE_STRING_LIST && rustdesk_hardware(&ids)
}

fn rustdesk_hardware(ids: &[u16]) -> bool {
    strings(ids).any(|id| String::from_utf16_lossy(id).eq_ignore_ascii_case("RustDeskIddDriver\0"))
}

fn monitor_container(path: &[u16]) -> Option<GUID> {
    let node = device_node(path)?;
    let mut container = GUID::zeroed();
    let mut size = size_of_val(&container) as u32;
    let mut kind = Default::default();
    let status = unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            &DEVPKEY_Device_ContainerId,
            &mut kind,
            Some((&raw mut container).cast()),
            &mut size,
            0,
        )
    };
    (status == CR_SUCCESS && kind == DEVPROP_TYPE_GUID && size == size_of_val(&container) as u32)
        .then_some(container)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_session_can_create_an_output_until_teardown_finishes() {
        let first = Reservation::acquire().unwrap();
        assert!(Reservation::acquire().is_err());
        drop(first);
        assert!(Reservation::acquire().is_ok());
    }

    #[test]
    fn only_accept_complete_driver_hardware_ids() {
        let matches = |ids: &str| rustdesk_hardware(&ids.encode_utf16().collect::<Vec<_>>());
        assert!(matches("other\0RUSTDESKIDDDRIVER\0\0"));
        assert!(!matches("RustDeskIddDriver Device\0\0"));
        assert!(!matches("other\0\0RustDeskIddDriver\0\0"));
        assert!(!matches("RustDeskIddDriver"));
    }

    #[test]
    fn invalid_monitor_paths_cannot_prove_ownership() {
        assert_eq!(monitor_container(&[0; 128]), None);
        assert_eq!(monitor_container(&[42; 128]), None);
    }
}

//! Cross-check each active CCD path against its physical GDI desktop region.
use super::Screen;
use windows::Win32::{
    Devices::Display::*,
    Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, POINT},
    Graphics::Gdi::{
        DISPLAYCONFIG_PATH_ACTIVE, GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFOEXW,
        MonitorFromPoint,
    },
    UI::{
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
        WindowsAndMessaging::MONITORINFOF_PRIMARY,
    },
};

const UNAVAILABLE: &str = "无法确认当前显示器布局，请检查 Windows 显示设置后重试";

pub(super) fn active() -> Result<Vec<Screen>, String> {
    // The caller can be either the UI thread or a capture thread.
    let prior = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    if prior.0.is_null() {
        return Err(UNAVAILABLE.into());
    }
    let screens = read();
    if unsafe { SetThreadDpiAwarenessContext(prior) }.0.is_null() {
        return Err(UNAVAILABLE.into());
    }
    screens.ok_or_else(|| UNAVAILABLE.into())
}

fn read() -> Option<Vec<Screen>> {
    const FLAGS: QUERY_DISPLAY_CONFIG_FLAGS = QDC_ONLY_ACTIVE_PATHS;
    for _ in 0..3 {
        let (mut n, mut m) = (0, 0);
        if unsafe { GetDisplayConfigBufferSizes(FLAGS, &mut n, &mut m) } != ERROR_SUCCESS
            || n == 0
            || m == 0
        {
            return None;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize];
        // SAFETY: both buffers are sized for their respective in/out counts.
        let status = unsafe {
            QueryDisplayConfig(
                FLAGS,
                &mut n,
                paths.as_mut_ptr(),
                &mut m,
                modes.as_mut_ptr(),
                None,
            )
        };
        if status == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        if status != ERROR_SUCCESS {
            return None;
        }
        let modes = modes.get(..m as usize)?;
        let mut screens = paths
            .get(..n as usize)?
            .iter()
            .map(|path| resolve(path, modes))
            .collect::<Option<Vec<_>>>()?;
        // Match the numbers used by "识别屏幕". Cloned paths share one HMONITOR.
        screens.sort_unstable_by_key(|s| (!s.primary(), s.monitor));
        if !screens.first()?.primary() {
            return None;
        }
        let (mut previous, mut number) = (0, 0);
        for screen in &mut screens {
            if screen.monitor != previous {
                number += 1;
                previous = screen.monitor;
            }
            screen.number = number;
        }
        return Some(screens);
    }
    None
}

fn resolve(path: &DISPLAYCONFIG_PATH_INFO, modes: &[DISPLAYCONFIG_MODE_INFO]) -> Option<Screen> {
    let (s, t) = (path.sourceInfo, path.targetInfo);
    if path.flags & DISPLAYCONFIG_PATH_ACTIVE == 0 || !t.targetAvailable.as_bool() {
        return None;
    }
    // QDC_ONLY_ACTIVE_PATHS without VIRTUAL_MODE_AWARE uses the full modeInfoIdx.
    let mode = modes.get(unsafe { s.Anonymous.modeInfoIdx } as usize)?;
    if mode.infoType != DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE
        || mode.adapterId != s.adapterId
        || mode.id != s.id
    {
        return None;
    }
    let source = unsafe { mode.Anonymous.sourceMode };
    let (x, y) = (source.position.x, source.position.y);
    let width = i32::try_from(source.width).ok()?;
    let height = i32::try_from(source.height).ok()?;
    let monitor = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) };
    if width == 0 || height == 0 || monitor.0.is_null() {
        return None;
    }
    let mut gdi = MONITORINFOEXW::default();
    gdi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if !unsafe { GetMonitorInfoW(monitor, (&raw mut gdi).cast()) }.as_bool() {
        return None;
    }
    let r = gdi.monitorInfo.rcMonitor;
    if (r.left, r.top, r.right, r.bottom) != (x, y, x.checked_add(width)?, y.checked_add(height)?)
        || (gdi.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0) != (x == 0 && y == 0)
    {
        return None;
    }

    let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
            adapterId: s.adapterId,
            id: s.id,
        },
        ..Default::default()
    };
    let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: t.adapterId,
            id: t.id,
        },
        ..Default::default()
    };
    // SAFETY: repr(C) request packets begin with a header and use their full size.
    if unsafe { DisplayConfigGetDeviceInfo((&raw mut name).cast()) } != 0
        || unsafe { DisplayConfigGetDeviceInfo((&raw mut target).cast()) } != 0
        || name.viewGdiDeviceName[0] == 0
        || !name.viewGdiDeviceName.contains(&0)
        || !target.monitorDevicePath.contains(&0)
        || gdi.szDevice != name.viewGdiDeviceName
    {
        return None;
    }
    Some(Screen {
        device: name.viewGdiDeviceName,
        x,
        y,
        width,
        height,
        source: (s.adapterId.HighPart, s.adapterId.LowPart, s.id),
        target: (t.adapterId.HighPart, t.adapterId.LowPart, t.id),
        path: target.monitorDevicePath,
        monitor: monitor.0 as usize,
        number: 0,
    })
}

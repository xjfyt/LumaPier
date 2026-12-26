//! Poll desktop duplication for a native-size, unrotated SDR primary.
//! Keep a single staging texture on the capture thread. Only a fresh
//! acquisition can update the caller's DIB; timeouts never map old pixels.
use super::{CAPTURE_ERROR, CURSORINFO, current_cursor};
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Foundation::{E_ACCESSDENIED, E_FAIL, HANDLE, POINT, RECT},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::*,
            Dxgi::{Common::*, *},
            Gdi::{HMONITOR, MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint},
        },
        System::{
            StationsAndDesktops::{GetThreadDesktop, GetUserObjectInformationW, UOI_IO},
            Threading::GetCurrentThreadId,
        },
    },
    core::{BOOL, Error, Interface, Result as WinResult},
};

// Query the thread's existing desktop. Never attach to a new one, including
// on DXGI_ERROR_ACCESS_LOST (a mode change or a desktop switch).
pub(super) fn check_desktop() -> Result<(), String> {
    let mut active = BOOL::default();
    // SAFETY: GetThreadDesktop returns a borrowed handle. UOI_IO writes a BOOL.
    unsafe {
        let desktop = GetThreadDesktop(GetCurrentThreadId()).map_err(|_| CAPTURE_ERROR)?;
        GetUserObjectInformationW(
            HANDLE(desktop.0),
            UOI_IO,
            Some((&raw mut active).cast()),
            size_of::<BOOL>() as u32,
            None,
        )
        .map_err(|_| CAPTURE_ERROR)?;
    }
    if active.as_bool() {
        Ok(())
    } else {
        Err(CAPTURE_ERROR.into())
    }
}

pub(super) fn fallback(error: Error) -> Result<(), String> {
    match error.code() {
        E_ACCESSDENIED | DXGI_ERROR_ACCESS_DENIED | DXGI_ERROR_SESSION_DISCONNECTED => {
            Err(CAPTURE_ERROR.into())
        }
        _ => check_desktop(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sample {
    Gdi,
    Idle,
    Composited,
    SeparateCursor,
}

pub(super) struct Stream {
    monitor: HMONITOR,
    factory: IDXGIFactory1,
    output: IDXGIOutputDuplication,
    context: ID3D11DeviceContext,
    staging: ID3D11Texture2D,
    size: (u32, u32),
    updates: Updates,
}

#[derive(Default)]
struct Updates {
    separate: bool,
    background: bool,
    probe: Option<Instant>,
    pointer: Option<DXGI_OUTDUPL_POINTER_POSITION>,
    drawn: Option<CURSORINFO>,
}

impl Updates {
    // RDP can report a pointer-only update after every GDI blit. Once the
    // staging texture has been invalidated, skip only duplicates confirmed
    // against the cursor used by that blit. A handle is an identity token
    // here, never dereferenced. sample still checks force and probe expiry.
    fn duplicate_pointer(
        &mut self,
        info: &DXGI_OUTDUPL_FRAME_INFO,
        current: impl FnOnce() -> Option<CURSORINFO>,
    ) -> bool {
        let at = info.PointerPosition;
        self.pointer.replace(at) == Some(at)
            && !self.background
            && info.PointerShapeBufferSize == 0
            && self.drawn.is_some()
            && self.drawn == current()
    }

    // On a pointer-only update the acquired resource need not contain a
    // new image. Reuse the clean background only while it still matches.
    fn sample(&mut self, desktop: bool, mouse: Option<bool>, force: bool, now: Instant) -> Sample {
        if let Some(visible) = mouse {
            self.separate = visible;
        }
        if desktop {
            self.background = true;
            self.probe = Some(now + PROBE_INTERVAL);
        } else if force
            || self.probe.is_none_or(|at| now >= at)
            || (mouse.is_some() && !self.background)
        {
            return Sample::Gdi;
        } else if mouse.is_none() {
            return Sample::Idle;
        }
        if self.separate {
            Sample::SeparateCursor
        } else {
            Sample::Composited
        }
    }

    // Some non-console sessions silently stop producing desktop frames.
    // While GDI sees changes keep sampling it until DXGI resumes.
    fn probed(&mut self, changed: bool, now: Instant) {
        self.background &= !changed;
        self.probe = (!changed).then(|| now + PROBE_INTERVAL);
    }
}

const PROBE_INTERVAL: Duration = Duration::from_millis(250);

fn matches_primary(desc: &DXGI_OUTPUT_DESC1, size: (i32, i32)) -> bool {
    desc.AttachedToDesktop.as_bool()
        && desc.DesktopCoordinates
            == RECT {
                left: 0,
                top: 0,
                right: size.0,
                bottom: size.1,
            }
        && desc.Rotation == DXGI_MODE_ROTATION_IDENTITY
        && desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709
}

// The display and hardware encoder can be on different adapters.
fn primary(factory: &IDXGIFactory1, size: (i32, i32)) -> WinResult<(IDXGIAdapter1, IDXGIOutput6)> {
    // SAFETY: We only query the factory and operate on successful COM results.
    unsafe {
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        for i in 0.. {
            let adapter = factory.EnumAdapters1(i)?;
            for j in 0.. {
                let output = match adapter.EnumOutputs(j) {
                    Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                    other => other?,
                };
                if output.GetDesc()?.Monitor != monitor {
                    continue;
                }
                let output: IDXGIOutput6 = output.cast()?;
                if matches_primary(&output.GetDesc1()?, size) {
                    return Ok((adapter, output));
                }
            }
        }
    }
    Err(DXGI_ERROR_NOT_FOUND.into())
}

impl Stream {
    pub(super) fn open(size: (i32, i32)) -> Result<Option<Self>, String> {
        match Self::create(size) {
            Ok(stream) => Ok(Some(stream)),
            Err(error) => {
                fallback(error)?;
                Ok(None)
            }
        }
    }

    fn create(size: (i32, i32)) -> WinResult<Self> {
        // SAFETY: The owning surface is thread-local. All output pointers are
        // valid for the call, and the returned interfaces own their references.
        unsafe {
            let factory = CreateDXGIFactory1()?;
            let (adapter, screen) = primary(&factory, size)?;
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(
                &adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                Default::default(),
                D3D11_CREATE_DEVICE_SINGLETHREADED,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device = device.ok_or(E_FAIL)?;
            let output = screen.DuplicateOutput(&device)?;
            let mode = output.GetDesc();
            let size = (size.0 as u32, size.1 as u32);
            if mode.Rotation != DXGI_MODE_ROTATION_IDENTITY
                || (mode.ModeDesc.Width, mode.ModeDesc.Height) != size
                || mode.ModeDesc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
            {
                return Err(DXGI_ERROR_UNSUPPORTED.into());
            }
            let desc = D3D11_TEXTURE2D_DESC {
                Width: size.0,
                Height: size.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: mode.ModeDesc.Format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_STAGING,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..Default::default()
            };
            let mut staging = None;
            device.CreateTexture2D(&desc, None, Some(&mut staging))?;
            Ok(Self {
                monitor: screen.GetDesc()?.Monitor,
                factory,
                output,
                context: context.ok_or(E_FAIL)?,
                staging: staging.ok_or(E_FAIL)?,
                size,
                updates: Updates::default(),
            })
        }
    }

    pub(super) fn probed(&mut self, changed: bool, drawn: Option<CURSORINFO>) {
        self.updates.drawn = drawn;
        self.updates.probed(changed, Instant::now());
    }

    pub(super) fn poll(&mut self, pixels: &mut [u8], force: bool) -> WinResult<Sample> {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;
        let desktop;
        // SAFETY: Plain output fields, zero timeout. Release every acquired
        // frame even if the texture type or geometry no longer matches.
        unsafe {
            if !self.factory.IsCurrent().as_bool()
                || self.monitor != MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY)
            {
                return Err(DXGI_ERROR_ACCESS_LOST.into());
            }
            match self.output.AcquireNextFrame(0, &mut info, &mut resource) {
                Err(error) if error.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                    return Ok(self.updates.sample(false, None, force, Instant::now()));
                }
                result => result?,
            }
            desktop = info.LastPresentTime != 0 || info.AccumulatedFrames != 0;
            let copied = if desktop {
                self.submit(resource)
            } else {
                Ok(())
            };
            self.output.ReleaseFrame()?;
            copied?;
        }
        // PointerPosition is valid only for a pointer update. A hidden
        // separate pointer can mean the image already includes the cursor.
        let mouse = (info.LastMouseUpdateTime != 0).then(|| info.PointerPosition.Visible.as_bool());
        let mouse = mouse.filter(|_| !self.updates.duplicate_pointer(&info, current_cursor));
        let sample = self.updates.sample(desktop, mouse, force, Instant::now());
        if matches!(sample, Sample::SeparateCursor | Sample::Composited) {
            match self.read(pixels) {
                Err(e) if e.code() == DXGI_ERROR_WAS_STILL_DRAWING => {
                    self.updates.background = false;
                    return Ok(Sample::Gdi);
                }
                result => result?,
            }
        }
        Ok(sample)
    }

    fn submit(&self, resource: Option<IDXGIResource>) -> WinResult<()> {
        let texture: ID3D11Texture2D = resource.ok_or(E_FAIL)?.cast()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: Check dimensions, format and shape before the asynchronous
        // copy. The acquired surface is never used after ReleaseFrame.
        unsafe {
            texture.GetDesc(&mut desc);
            if (desc.Width, desc.Height) != self.size
                || desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
                || desc.MipLevels != 1
                || desc.ArraySize != 1
                || desc.SampleDesc.Count != 1
                || desc.SampleDesc.Quality != 0
            {
                return Err(DXGI_ERROR_ACCESS_LOST.into());
            }
            self.context.CopyResource(&self.staging, &texture);
            self.context.Flush();
        }
        Ok(())
    }

    fn read(&self, pixels: &mut [u8]) -> WinResult<()> {
        let stride = self.size.0 as usize * 4;
        if pixels.len() != stride * self.size.1 as usize {
            return Err(E_FAIL.into());
        }
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // In a remote Windows session staging an HD frame can take over
        // 5 ms. Allow up to one 60 Hz tick before paying for a second capture.
        let deadline = Instant::now() + Duration::from_millis(16);
        loop {
            // SAFETY: One staging subresource, never mapped across calls.
            let result = unsafe {
                self.context.Map(
                    &self.staging,
                    0,
                    D3D11_MAP_READ,
                    D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32,
                    Some(&mut mapped),
                )
            };
            match result {
                Err(error)
                    if error.code() == DXGI_ERROR_WAS_STILL_DRAWING
                        && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_micros(150))
                }
                result => break result?,
            }
        }
        let pitch = mapped.RowPitch as usize;
        let valid = !mapped.pData.is_null() && pitch >= stride;
        // SAFETY: The checked BGRA texture has precisely height rows.
        // Read only the pixel bytes and never include the pitch padding.
        unsafe {
            if valid {
                for (y, row) in pixels.chunks_exact_mut(stride).enumerate() {
                    let from = mapped.pData.cast::<u8>().add(y * pitch);
                    std::ptr::copy_nonoverlapping(from, row.as_mut_ptr(), stride);
                }
            }
            self.context.Unmap(&self.staging, 0);
        }
        if valid { Ok(()) } else { Err(E_FAIL.into()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_native_unrotated_sdr_desktop_is_eligible() {
        let size = (1920, 1080);
        let mut display = DXGI_OUTPUT_DESC1 {
            AttachedToDesktop: true.into(),
            DesktopCoordinates: RECT {
                right: 1920,
                bottom: 1080,
                ..Default::default()
            },
            Rotation: DXGI_MODE_ROTATION_IDENTITY,
            ColorSpace: DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
            ..Default::default()
        };
        assert!(matches_primary(&display, size));
        assert!(!matches_primary(&display, (1280, 720)));
        display.Rotation = DXGI_MODE_ROTATION_ROTATE180;
        assert!(!matches_primary(&display, size));
        display.Rotation = DXGI_MODE_ROTATION_IDENTITY;
        display.ColorSpace = DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
        assert!(!matches_primary(&display, size));
    }

    #[test]
    fn duplicate_pointer_cannot_revive_stale_pixels_or_cancel_verification() {
        let mut updates = Updates::default();
        let info = DXGI_OUTDUPL_FRAME_INFO {
            LastMouseUpdateTime: 1,
            ..Default::default()
        };
        let cursor = CURSORINFO::default();
        let t = Instant::now();
        updates.sample(true, Some(false), false, t);
        assert!(!updates.duplicate_pointer(&info, || Some(cursor)));
        updates.drawn = Some(cursor);
        updates.probed(true, t);
        assert!(updates.duplicate_pointer(&info, || Some(cursor)));
        assert_eq!(updates.sample(false, None, false, t), Sample::Gdi);
        updates.probed(false, t);
        assert!(updates.duplicate_pointer(&info, || Some(cursor)));
        assert_eq!(updates.sample(false, None, false, t), Sample::Idle);
        assert_eq!(updates.sample(false, None, true, t), Sample::Gdi);
        assert_eq!(updates.sample(false, Some(true), false, t), Sample::Gdi);
        let due = t + PROBE_INTERVAL;
        assert_eq!(updates.sample(false, None, false, due), Sample::Gdi);
        assert_eq!(
            updates.sample(true, None, false, due),
            Sample::SeparateCursor
        );
    }

    #[test]
    fn either_cursor_can_invalidate_a_duplicate() {
        let mut info = DXGI_OUTDUPL_FRAME_INFO {
            LastMouseUpdateTime: 1,
            ..Default::default()
        };
        let cursor = CURSORINFO::default();
        let mut updates = Updates {
            pointer: Some(info.PointerPosition),
            drawn: Some(cursor),
            ..Default::default()
        };
        assert!(!updates.duplicate_pointer(&info, || None));
        let mut moved = cursor;
        moved.ptScreenPos.x += 1;
        assert!(!updates.duplicate_pointer(&info, || Some(moved)));
        info.PointerPosition.Position.y += 1;
        assert!(!updates.duplicate_pointer(&info, || Some(cursor)));
        info.PointerPosition.Visible = true.into();
        assert!(!updates.duplicate_pointer(&info, || Some(cursor)));
        info.PointerShapeBufferSize = 4;
        assert!(!updates.duplicate_pointer(&info, || Some(cursor)));
    }

    #[test]
    fn a_stalled_desktop_still_answers_refreshes_and_tracks_gdi_activity() {
        let t = Instant::now();
        let mut updates = Updates::default();
        assert_eq!(updates.sample(false, None, false, t), Sample::Gdi);
        assert_eq!(updates.sample(true, None, false, t), Sample::Composited);
        assert_eq!(updates.sample(false, None, false, t), Sample::Idle);
        assert_eq!(updates.sample(false, None, true, t), Sample::Gdi);
        let later = t + PROBE_INTERVAL;
        assert_eq!(updates.sample(false, Some(true), false, later), Sample::Gdi);
        assert_eq!(updates.sample(false, None, false, later), Sample::Gdi);
        updates.probed(true, later);
        assert_eq!(updates.sample(false, None, false, later), Sample::Gdi);
        updates.probed(false, later);
        assert_eq!(updates.sample(false, None, false, later), Sample::Idle);
    }

    #[test]
    fn an_unchanged_forced_probe_keeps_the_background_for_cursor_updates() {
        let mut updates = Updates::default();
        let t = Instant::now();
        updates.sample(true, Some(true), false, t);
        assert_eq!(updates.sample(false, None, true, t), Sample::Gdi);
        updates.probed(false, t);
        assert_eq!(
            updates.sample(false, Some(true), false, t),
            Sample::SeparateCursor
        );
        assert_eq!(
            updates.sample(false, Some(true), false, t + PROBE_INTERVAL),
            Sample::Gdi
        );
    }

    #[test]
    fn pointer_only_updates_never_restore_a_background_replaced_by_gdi() {
        let t = Instant::now();
        let mut updates = Updates::default();
        assert_eq!(updates.sample(false, Some(true), false, t), Sample::Gdi);
        assert_eq!(updates.sample(true, None, false, t), Sample::SeparateCursor);
        assert_eq!(
            updates.sample(false, Some(false), false, t),
            Sample::Composited
        );
        assert_eq!(
            updates.sample(false, Some(true), false, t),
            Sample::SeparateCursor
        );
        assert_eq!(updates.sample(false, Some(true), true, t), Sample::Gdi);
        updates.probed(true, t);
        assert_eq!(updates.sample(false, Some(true), false, t), Sample::Gdi);
    }
}

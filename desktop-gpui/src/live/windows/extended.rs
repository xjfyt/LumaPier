//! An extension must never use the primary DXGI stream or a desktop-wide DC.
use super::*;
use ::windows::core::PCWSTR;

const ERROR: &str = "无法读取已选副屏，请检查扩展模式和桌面锁定状态";

fn output_size((w, h): (i32, i32), ceiling: (u32, u32)) -> (i32, i32) {
    // The mobile profile describes a landscape box. Match its long edge to
    // the leased output without rotating pixels or increasing the budget.
    let bounds = if h > w {
        (ceiling.1, ceiling.0)
    } else {
        ceiling
    };
    fit(w, h, bounds)
}

pub(super) fn frame(
    lease: &ScreenLease,
    surface: &mut Option<Surface>,
    ceiling: (u32, u32),
    previous: Option<&mut Arc<RgbImage>>,
) -> Result<Option<RgbImage>, String> {
    let mut screen = Screen::per_monitor().map_err(|_| ERROR)?;
    duplication::check_desktop().map_err(|_| ERROR)?;
    lease.validate()?;
    let target = lease.screen();
    let origin = (target.x, target.y);
    let size = (target.width, target.height);
    if target.device[0] == 0
        || !target.device.contains(&0)
        || local_point((0, 0), origin, size).is_some()
    {
        return Err(ERROR.into());
    }
    // SAFETY: Both parameters point at the same NUL-terminated device name.
    // A null device could select the primary display. Only use local (0, 0)
    // for the blit; global coordinates are needed for the cursor alone.
    let device = PCWSTR(target.device.as_ptr());
    screen.created = true;
    screen.dc = unsafe { CreateDCW(device, device, None, None) };
    if screen.dc.is_invalid() {
        return Err(ERROR.into());
    }
    let physical = unsafe {
        (
            GetDeviceCaps(Some(screen.dc), HORZRES),
            GetDeviceCaps(Some(screen.dc), VERTRES),
        )
    };
    if physical != size || size.0 <= 0 || size.1 <= 0 {
        return Err(ERROR.into());
    }

    let output = output_size(size, ceiling);
    if surface.as_ref().is_none_or(|s| s.size != output) {
        let mut next = Surface::capture(screen.dc, size, output).map_err(|_| ERROR)?;
        next.origin = origin;
        *surface = Some(next);
    }
    let frame = surface
        .as_mut()
        .ok_or(ERROR)?
        .grab(screen.dc, size.0, size.1, previous, Sample::Gdi)
        .map_err(|_| ERROR)?;
    // Discard even an unchanged sample on a switch. Ok(None) would let the
    // encoder resend a repair from the last snapshot.
    lease.validate()?;
    duplication::check_desktop().map_err(|_| ERROR)?;
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::windows::Win32::Foundation::COLORREF;

    #[test]
    fn extension_fits_the_route_budget_in_the_selected_orientation() {
        let direct = (1920, 1080);
        let relay = (1280, 720);
        assert_eq!(output_size((1080, 1920), direct), (1080, 1920));
        assert_eq!(output_size((1080, 1920), relay), (720, 1280));
        assert_eq!(output_size((1200, 1600), direct), (1080, 1440));
        assert_eq!(output_size((480, 800), relay), (480, 800));
        assert_eq!(output_size((3840, 2160), direct), (1920, 1080));
    }

    #[test]
    fn named_output_blits_from_local_zero_and_reuses_unchanged_pixels() {
        // Both DCs are offscreen. A nonzero desktop origin must not offset
        // or clip the blit from the output's own coordinate space.
        let source = Surface::new(HDC::default(), 8, 4).unwrap();
        for y in 0..4 {
            for x in 0..8 {
                let rgb = if x < 4 { 0x0000ff } else { 0xff0000 };
                assert!(unsafe { SetPixelV(source.memory, x, y, COLORREF(rgb)) }.as_bool());
            }
        }
        let mut output = Surface::capture(source.memory, (8, 4), (4, 2)).unwrap();
        output.origin = (-100_000, -100_000);
        let image = output
            .grab(source.memory, 8, 4, None, Sample::Gdi)
            .unwrap()
            .unwrap();
        assert_eq!(image.dimensions(), (4, 2));
        assert_eq!(image.get_pixel(0, 0).0, [255, 0, 0]);
        assert_eq!(image.get_pixel(3, 1).0, [0, 0, 255]);
        let mut previous = Arc::new(image);
        assert!(
            output
                .grab(source.memory, 8, 4, Some(&mut previous), Sample::Gdi)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn cursor_is_local_to_the_extension_before_scaling() {
        let origin = (-1920, -240);
        let size = (1920, 1080);
        assert_eq!(local_point(origin, origin, size), Some((0, 0)));
        assert_eq!(local_point((-1, 839), origin, size), Some((1919, 1079)));
        assert_eq!(local_point((0, 0), origin, size), None);
        assert_eq!(local_point((-100, 840), origin, size), None);
        let (x, y) = local_point((-1020, 300), origin, size).unwrap();
        let output = output_size(size, (1280, 720));
        assert_eq!(cursor_axis(x, 12, 48, size.0, output.0), (592, 32));
        assert_eq!(cursor_axis(y, 12, 48, size.1, output.1), (352, 32));
        assert_eq!(
            local_point((1980, 55), (1920, 0), (1080, 1920)),
            Some((60, 55))
        );
    }
}

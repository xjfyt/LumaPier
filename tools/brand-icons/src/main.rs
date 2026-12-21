//! Render all default LumaPier icons from the Linux scalable application mark.
use resvg::{tiny_skia, usvg};
use std::{
    collections::HashMap,
    env,
    error::Error,
    fs,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Style {
    Clear,
    Black,
    White,
    Square,
    Round,
    Mac,
    Adaptive,
    Maskable,
}

fn render(tree: &usvg::Tree, size: u32, style: Style) -> Result<Vec<u8>> {
    use Style::*;
    // Supersample small marks. Downsample premultiplied pixels to avoid colour fringes.
    let samples = if size <= 128 {
        4
    } else if size <= 512 {
        2
    } else {
        1
    };
    let side = size * samples;
    let width = side as f32;
    let mut pixels = tiny_skia::Pixmap::new(side, side).ok_or("Invalid canvas")?;
    let scale = match style {
        Clear | White | Black => 1.0,
        Square => 0.82,
        Mac | Round | Maskable => 0.68,
        // The upper wing tips must stay inside the 66/108 Android safe circle.
        Adaptive => 0.52,
    };
    let inset = width * (1.0 - scale) * 0.5;
    let transform = tiny_skia::Transform::from_scale(
        width * scale / tree.size().width(),
        width * scale / tree.size().height(),
    )
    .post_translate(inset, inset);
    resvg::render(tree, transform, &mut pixels.as_mut());

    let opaque = matches!(style, Square | Maskable);
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let mut total = [0u32; 4];
            for sy in y * samples..(y + 1) * samples {
                for sx in x * samples..(x + 1) * samples {
                    let offset = ((sy * side + sx) * 4) as usize;
                    let pixel = &pixels.data()[offset..offset + 4];
                    let underlay = if opaque {
                        true
                    } else if matches!(style, Round | Mac) {
                        let dx = ((sx as f32 + 0.5) / width - 0.5).abs();
                        let dy = ((sy as f32 + 0.5) / width - 0.5).abs();
                        match style {
                            Round => dx * dx + dy * dy <= 0.5 * 0.5,
                            _ => {
                                (dx - 0.245).max(0.0).powi(2) + (dy - 0.245).max(0.0).powi(2)
                                    <= 0.165 * 0.165
                            }
                        }
                    } else {
                        false
                    };
                    let background = if underlay { 255 - pixel[3] } else { 0 };
                    for i in 0..4 {
                        total[i] += u32::from(pixel[i]) + u32::from(background);
                    }
                }
            }
            let count = samples * samples;
            let alpha = (total[3] + count / 2) / count;
            for channel in &total[..3] {
                let value = match style {
                    _ if alpha == 0 => 0,
                    Black => 0,
                    White => 255,
                    _ => (channel * 255 + total[3] / 2) / total[3],
                };
                data.push(value.min(255) as u8);
            }
            if !opaque {
                data.push(alpha as u8);
            }
        }
    }

    let mut output = Vec::new();
    let mut encoder = png::Encoder::new(&mut output, size, size);
    encoder.set_color(if opaque {
        png::ColorType::Rgb
    } else {
        png::ColorType::Rgba
    });
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Balanced);
    encoder.write_header()?.write_image_data(&data)?;
    Ok(output)
}

// Both modern ICO and ICNS store a separate PNG at each display resolution.
fn ico(layers: &[(u32, &[u8])]) -> Vec<u8> {
    let mut file = vec![0, 0, 1, 0];
    file.extend_from_slice(&(layers.len() as u16).to_le_bytes());
    let mut offset = (6 + 16 * layers.len()) as u32;
    for &(size, bytes) in layers {
        let dimension = if size == 256 { 0 } else { size as u8 };
        file.extend_from_slice(&[dimension, dimension, 0, 0, 1, 0, 32, 0]);
        file.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        file.extend_from_slice(&offset.to_le_bytes());
        offset += bytes.len() as u32;
    }
    for &(_, bytes) in layers {
        file.extend_from_slice(bytes);
    }
    file
}

fn icns(layers: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
    let mut file = b"icns\0\0\0\0".to_vec();
    for &(name, bytes) in layers {
        file.extend_from_slice(name);
        file.extend_from_slice(&(8 + bytes.len() as u32).to_be_bytes());
        file.extend_from_slice(bytes);
    }
    let len = file.len() as u32;
    file[4..8].copy_from_slice(&len.to_be_bytes());
    file
}

fn main() -> Result<()> {
    use Style::*;
    let mut check = false;
    let mut web = None;
    let mut args = env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--check" {
            check = true;
        } else if arg == "--web-dir" {
            web = Some(PathBuf::from(args.next().ok_or("Missing web directory")?));
        } else {
            return Err("Usage: lumapier-brand-icons [--check] [--web-dir DIR]".into());
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let tree = usvg::Tree::from_data(
        &fs::read(root.join("res/scalable.svg"))?,
        &Default::default(),
    )?;
    let mut total = 0;
    let mut output = |file: &Path, bytes: &[u8]| -> Result<()> {
        let path = root.join(file);
        if check {
            if fs::read(&path)? != bytes {
                return Err(format!("Stale icon: {}", path.display()).into());
            }
        } else {
            fs::write(&path, bytes)?;
        }
        total += 1;
        Ok(())
    };
    if let Some(dir) = web {
        let dir = env::current_dir()?.join(dir);
        if !check {
            fs::create_dir_all(&dir)?;
        }
        for n in [192, 512] {
            output(
                &dir.join(format!("Icon-{n}.png")),
                &render(&tree, n, Clear)?,
            )?;
            output(
                &dir.join(format!("Icon-maskable-{n}.png")),
                &render(&tree, n, Maskable)?,
            )?;
        }
    }

    let mut png = HashMap::new();
    for n in [16, 20, 24, 32, 40, 48, 64, 96, 128, 256, 512, 1024] {
        for style in [Clear, Mac] {
            png.insert((n, style), render(&tree, n, style)?);
        }
    }
    for (file, n) in [
        ("32x32", 32),
        ("64x64", 64),
        ("128x128", 128),
        ("128x128@2x", 256),
        ("icon", 1024),
    ] {
        output(&root.join(format!("res/{file}.png")), &png[&(n, Clear)])?;
    }
    let sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];
    let win = ico(&sizes.map(|n| (n, png[&(n, Clear)].as_slice())));
    output(Path::new("res/icon.ico"), &win)?;
    output(
        Path::new("flutter/windows/runner/resources/app_icon.ico"),
        &win,
    )?;
    output(
        Path::new("res/tray-icon.ico"),
        &ico(&[(32, &png[&(32, Clear)])]),
    )?;

    let apple = [
        (b"icp4", 16),
        (b"icp5", 32),
        (b"icp6", 64),
        (b"ic07", 128),
        (b"ic08", 256),
        (b"ic09", 512),
        (b"ic10", 1024),
        (b"ic11", 32),
        (b"ic12", 64),
        (b"ic13", 256),
        (b"ic14", 512),
    ];
    output(
        Path::new("flutter/macos/Runner/AppIcon.icns"),
        &icns(&apple.map(|(name, n)| (name, png[&(n, Mac)].as_slice()))),
    )?;
    output(Path::new("res/mac-icon.png"), &png[&(1024, Mac)])?;
    output(
        Path::new("res/mac-tray-dark-x2.png"),
        &render(&tree, 60, White)?,
    )?;
    output(
        Path::new("res/mac-tray-light-x2.png"),
        &render(&tree, 48, Black)?,
    )?;

    let ios = root.join("flutter/ios/Runner/Assets.xcassets/AppIcon.appiconset");
    // Use an explicit inventory so missing files can be recreated and checked.
    let catalog = fs::read_to_string(ios.join("Contents.json"))?;
    for (points, scales) in [
        (20.0, 1..=3),
        (29.0, 1..=3),
        (40.0, 1..=3),
        (60.0, 2..=3),
        (76.0, 1..=2),
        (83.5, 2..=2),
        (1024.0, 1..=1),
    ] {
        for scale in scales {
            let name = format!("Icon-App-{points}x{points}@{scale}x.png");
            if !catalog.contains(&name) {
                return Err(format!("Missing iOS catalog entry {name}").into());
            }
            let size = (points * f64::from(scale)) as u32;
            output(&ios.join(name), &render(&tree, size, Square)?)?;
        }
    }
    output(
        Path::new("fastlane/metadata/android/en-US/images/icon.png"),
        &render(&tree, 256, Square)?,
    )?;
    for (dpi, n) in [
        ("mdpi", 48),
        ("hdpi", 72),
        ("xhdpi", 96),
        ("xxhdpi", 144),
        ("xxxhdpi", 192),
    ] {
        let dir = root.join(format!("flutter/android/app/src/main/res/mipmap-{dpi}"));
        for (name, size, style) in [
            ("ic_launcher", n, Clear),
            ("ic_launcher_round", n, Round),
            ("ic_launcher_foreground", n * 9 / 4, Adaptive),
            ("ic_stat_logo", n / 2, White),
        ] {
            output(
                &dir.join(format!("{name}.png")),
                &render(&tree, size, style)?,
            )?;
        }
    }
    println!(
        "{} {total} icons",
        if check { "Verified" } else { "Generated" }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(style: Style) -> Result<(png::OutputInfo, Vec<u8>)> {
        let tree = usvg::Tree::from_data(
            include_bytes!("../../../res/scalable.svg"),
            &Default::default(),
        )?;
        let image = render(&tree, 108, style)?;
        let mut decoder = png::Decoder::new(std::io::Cursor::new(image)).read_info()?;
        let mut dst = vec![0; 108 * 108 * 4];
        let info = decoder.next_frame(&mut dst)?;
        Ok((info, dst))
    }

    #[test]
    fn ios_is_rgb_and_monochrome_keeps_transparency() -> Result<()> {
        assert_eq!(pixels(Style::Square)?.0.color_type, png::ColorType::Rgb);
        for style in [Style::Black, Style::White] {
            let (info, bytes) = pixels(style)?;
            assert_eq!(info.color_type, png::ColorType::Rgba);
            let ink = if style == Style::Black { 0 } else { 255 };
            assert_eq!(bytes[3], 0);
            assert!(bytes.chunks_exact(4).any(|p| p[3] == 255));
            assert!(bytes
                .chunks_exact(4)
                .all(|p| p[3] == 0 || p[..3] == [ink; 3]));
        }
        Ok(())
    }

    #[test]
    fn adaptive_icon_fits_android_safe_circle() -> Result<()> {
        let (_, bytes) = pixels(Style::Adaptive)?;
        for (index, pixel) in bytes.chunks_exact(4).enumerate() {
            let dx = (index % 108) as f64 - 53.5;
            let dy = (index / 108) as f64 - 53.5;
            assert!(pixel[3] == 0 || dx.hypot(dy) <= 33.0);
        }
        Ok(())
    }

    #[test]
    fn container_offsets_and_endianness() {
        let ico = ico(&[(16, b"AB"), (256, b"C")]);
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 2, 0]);
        assert_eq!(&ico[18..22], &[38, 0, 0, 0]);
        assert_eq!(&ico[22..24], &[0, 0]);
        assert_eq!(&ico[34..], &[40, 0, 0, 0, b'A', b'B', b'C']);
        assert_eq!(icns(&[(b"ic08", b"AB")]), b"icns\0\0\0\x12ic08\0\0\0\x0aAB");
    }
}

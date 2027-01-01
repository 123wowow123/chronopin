use super::*;
use image::{
    ImageFormat, Rgba, RgbaImage,
    imageops::{FilterType, resize},
};
use std::io::Cursor;
// Scan-convert the arcs and cubic sides in the site's three-pin mark.
// Pull the palette and transforms from the same SVG served by Axum.
const MARK: &str = include_str!("../../../../static/logo.svg");
fn half_width(y: f64) -> f64 {
    if y <= 12. {
        return (121. - (12. - y).powi(2)).max(0.).sqrt();
    }
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..20 {
        let t = (lo + hi) / 2.;
        let u = 1. - t;
        let height =
            12. * u * u * u + 3. * 21.7 * u * u * t + 3. * 31. * u * t * t + 31. * t * t * t;
        if height < y { lo = t } else { hi = t }
    }
    let u = 1. - lo;
    11. * u * u * u + 33. * u * u * lo + 3.3 * u * lo * lo
}
fn tile(size: u32, share: f64, dark: bool, badge: bool) -> Result<Vec<u8>> {
    let n = size * 4;
    let bg = if dark {
        Rgba([17u8, 17, 17, 255])
    } else {
        Rgba([0u8; 4])
    };
    let mut canvas = RgbaImage::from_pixel(n, n, bg);
    let pins = Regex::new(
        r##"fill="#([a-fA-F0-9]{6})" transform="translate\(([\d.]+) ([\d.]+)\) scale\(([\d.]+)\)"##,
    )?;
    let mut count = 0;
    for m in pins.captures_iter(MARK) {
        count += 1;
        let rgb = hex::decode(&m[1])?;
        let color = if badge {
            Rgba([255; 4])
        } else {
            Rgba([rgb[0], rgb[1], rgb[2], 255])
        };
        let scale = m[4].parse::<f64>()? * n as f64 * share / 31.2;
        let center = |value: f64| (value - 15.6) * n as f64 * share / 31.2 + n as f64 / 2.;
        let x = center(m[2].parse()?);
        let y = center(m[3].parse::<f64>()? - 2.3);
        for row in 0..n {
            let dy = 31. + (row as f64 + 0.5 - y) / scale;
            if !(1.0..=31.).contains(&dy) {
                continue;
            }
            let width = half_width(dy) * scale;
            for col in ((x - width).floor().max(0.) as u32)..((x + width).ceil() as u32).min(n) {
                let dx = (col as f64 + 0.5 - x).abs();
                if dx <= width && (dx / scale).powi(2) + (dy - 12.).powi(2) >= 4.5f64.powi(2) {
                    canvas.put_pixel(col, row, color);
                }
            }
        }
    }
    if count != 3 {
        return Err("Unexpected logo geometry".into());
    }
    let mut out = Cursor::new(vec![]);
    let mut icon = resize(&canvas, size, size, FilterType::Lanczos3);
    if !dark {
        for pixel in icon.pixels_mut() {
            if let Some(alpha) = std::num::NonZeroU32::new(pixel[3] as u32) {
                for channel in &mut pixel.0[..3] {
                    *channel = ((*channel as u32 * 255 + alpha.get() / 2) / alpha).min(255) as u8;
                }
            }
        }
    }
    icon.write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}
fn ico() -> Result<Vec<u8>> {
    let mut data = vec![0u8; 6 + 3 * 16];
    data[2] = 1;
    data[4] = 3;
    for (i, size) in [16u32, 32, 48].into_iter().enumerate() {
        let png = tile(size, 1., false, false)?;
        let entry = 6 + 16 * i;
        let offset = data.len() as u32;
        data[entry..entry + 8].copy_from_slice(&[size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        data[entry + 8..entry + 12].copy_from_slice(&(png.len() as u32).to_le_bytes());
        data[entry + 12..entry + 16].copy_from_slice(&offset.to_le_bytes());
        data.extend(png);
    }
    Ok(data)
}
pub(super) fn build(root: &Path, args: &[String]) -> Result<()> {
    let flags = parse(args, &["dry-run"], &["out"])?;
    let out = flags
        .get("out")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("public"));
    let write = |name: &str, bytes: Vec<u8>| -> Result<()> {
        println!("{name}: {} bytes", bytes.len());
        if !flags.contains_key("dry-run") {
            save(&out.join(name), &bytes)?
        }
        Ok(())
    };
    write("favicon.ico", ico()?)?;
    for (name, size, share, dark, badge) in [
        ("apple-touch-icon.png", 180, 128. / 180., true, false),
        ("icons/icon-192.png", 192, 0.72, true, false),
        ("icons/icon-512.png", 512, 0.72, true, false),
        ("icons/icon-maskable-512.png", 512, 0.5, true, false),
        ("icons/badge-96.png", 96, 0.9, false, true),
        ("icons/email-logo.png", 96, 1., false, false),
    ] {
        write(name, tile(size, share, dark, badge)?)?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multi_size_icon() {
        let bytes = ico().unwrap();
        assert_eq!(&bytes[..6], &[0, 0, 1, 0, 3, 0]);
        for i in 0..3 {
            let entry = 6 + 16 * i;
            let offset =
                u32::from_le_bytes(bytes[entry + 12..entry + 16].try_into().unwrap()) as usize;
            let image = image::load_from_memory(&bytes[offset..])
                .unwrap()
                .into_rgba8();
            assert_eq!(image.width(), bytes[entry] as u32);
            assert!(image.pixels().any(|p| p[3] == 255));
            assert_eq!(image.get_pixel(0, 0)[3], 0);
        }
    }
}

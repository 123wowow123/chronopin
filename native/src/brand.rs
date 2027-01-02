use image::{
    Rgba, RgbaImage,
    imageops::{FilterType, resize},
};
use regex::Regex;
// Scan-convert the arcs and cubic sides in the site's three-pin mark.
// Pull the palette and transforms from the same SVG served by Axum.
const MARK: &str = include_str!("../static/logo.svg");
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
pub(crate) fn mark(
    size: u32,
    share: f64,
    dark: bool,
    badge: bool,
) -> Result<RgbaImage, Box<dyn std::error::Error>> {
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
    Ok(icon)
}

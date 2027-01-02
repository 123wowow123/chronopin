use super::*;
mod local;
use ab_glyph::{Font, ScaleFont};
use lettering::{FONT, draw_at};

const TEXT: [u8; 3] = [237; 3];
const MUTED: [u8; 3] = [154, 162, 184];
const CORAL: [u8; 3] = [255, 90, 77];

fn scale(px: u32) -> f32 {
    px as f32 * FONT.height_unscaled() / FONT.units_per_em().unwrap_or(1000.)
}
fn width(text: &str, px: u32) -> u32 {
    let font = FONT.as_scaled(scale(px));
    text.chars()
        .map(|c| font.h_advance(font.glyph_id(c)))
        .sum::<f32>()
        .ceil() as u32
}
fn draw(canvas: &mut RgbImage, s: &str, x: u32, baseline: u32, px: u32, color: [u8; 3]) {
    draw_at(canvas, s, x as f32, baseline as i32, scale(px), color)
}
fn lines(s: &str, px: u32, max: u32) -> Vec<String> {
    let mut result = Vec::new();
    let mut line = String::new();
    for word in s.split_whitespace() {
        if !line.is_empty() {
            if width(&format!("{line} {word}"), px) > max {
                result.push(std::mem::take(&mut line));
            } else {
                line.push(' ');
            }
        }
        for ch in word.chars() {
            line.push(ch);
            if width(&line, px) > max {
                line.pop();
                result.push(std::mem::take(&mut line));
                line.push(ch);
            }
        }
    }
    if !line.is_empty() {
        result.push(line);
    }
    result
}
fn fit(s: &str, px: u32, max: u32) -> String {
    if width(s, px) <= max {
        return s.into();
    }
    let mut text: String = s.chars().take(120).collect();
    while width(&text, px) + width("…", px) > max && !text.is_empty() {
        text.pop();
    }
    format!("{}…", text.trim_end())
}

fn rounded(w: u32, h: u32, r: u32, x: u32, y: u32) -> bool {
    let dx = x.abs_diff(x.clamp(r, w - 1 - r));
    let dy = y.abs_diff(y.clamp(r, h - 1 - r));
    dx * dx + dy * dy <= r * r
}
fn panel(canvas: &mut RgbImage, rect: [u32; 4], r: u32, dark: bool, border: bool) {
    let [x, y, w, h] = rect;
    for i in 0..w {
        for j in 0..h {
            if !rounded(w, h, r, i, j) {
                continue;
            }
            let edge = border
                && (i == 0
                    || j == 0
                    || i == w - 1
                    || j == h - 1
                    || !rounded(w - 2, h - 2, r - 1, i - 1, j - 1));
            let alpha = if dark {
                0.8
            } else if edge {
                0.21
            } else if border {
                0.08
            } else {
                0.1
            };
            let pixel = canvas.get_pixel_mut(x + i, y + j);
            for (value, tint) in
                pixel
                    .0
                    .iter_mut()
                    .zip(if dark { [11., 13., 18.] } else { [255.; 3] })
            {
                *value = (*value as f32 * (1. - alpha) + tint * alpha) as u8;
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Countdown {
    Cancelled,
    Live,
    Past(i64),
    Future(i64, bool),
    Undated,
}
fn countdown(pin: &Pin, now: i64) -> Countdown {
    if pin.status == "cancelled" {
        return Countdown::Cancelled;
    }
    let Some(start) = pin.start else {
        return Countdown::Undated;
    };
    let end = pin.end.unwrap_or(start + 10800);
    if now >= start && now <= end {
        Countdown::Live
    } else if now > end {
        Countdown::Past(((now - end) / 86400).max(1))
    } else {
        Countdown::Future((start - now) / 3600, pin.status == "estimated")
    }
}
fn tile(canvas: &mut RgbImage, x: u32, n: &str, unit: &str) -> u32 {
    let w = 110.max(width(n, 52).max(width(unit, 18)) + 40);
    panel(canvas, [x, 470, w, 104], 16, false, true);
    draw(canvas, n, x + (w - width(n, 52)) / 2, 530, 52, TEXT);
    draw(canvas, unit, x + (w - width(unit, 18)) / 2, 558, 18, MUTED);
    x + w + 14
}
fn timing(canvas: &mut RgbImage, state: Countdown) {
    match state {
        Countdown::Cancelled => draw(canvas, "● Cancelled", 56, 564, 34, CORAL),
        Countdown::Live => draw(canvas, "● Happening now", 56, 564, 34, [61, 220, 151]),
        Countdown::Past(days) => {
            tile(
                canvas,
                56,
                &days.to_string(),
                if days == 1 { "DAY AGO" } else { "DAYS AGO" },
            );
        }
        Countdown::Future(hours, predicted) => {
            let x = tile(canvas, 56, &(hours / 24).to_string(), "DAYS");
            let x = tile(canvas, x, &format!("{:02}", hours % 24), "HRS");
            if predicted {
                draw(canvas, "Predicted", x, 530, 22, [181, 123, 255]);
            }
        }
        Countdown::Undated => {}
    }
}
fn info(canvas: &mut RgbImage, pin: &Pin, has_map: bool) {
    let max = if has_map { 616 } else { 1088 };
    let date = pin
        .start
        .and_then(|start| chrono::DateTime::from_timestamp(start, 0))
        .map(|date| date.format("%b %-d, %Y").to_string())
        .unwrap_or_default();
    let meta = [
        date.as_str(),
        &pin.company,
        if has_map { "" } else { &pin.place },
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let category = crate::pages::locale::label(pin.lang, &pin.category);
    let tag_height = if category.is_empty() { 0 } else { 54 };
    let mut meta = lines(&meta.chars().take(240).collect::<String>(), 26, max);
    if meta.len() > 2 {
        meta[1] = fit(&meta[1..].join(" "), 26, max);
        meta.truncate(2);
    }
    let meta_height = if meta.is_empty() {
        0
    } else {
        16 + 30 * meta.len() as u32
    };
    let mut px = match pin.title.chars().count() {
        0..=40 => 58,
        41..=70 => 48,
        _ => 40,
    };
    let (rows, step, height) = loop {
        let rows = lines(&pin.title, px, max);
        let step = px * 112 / 100;
        let height = tag_height + step * rows.len() as u32 + meta_height;
        if height <= 342 || px <= 24 {
            break (rows, step, height);
        }
        px -= 2;
    };
    let mut y = 100 + (370 - height.min(370)) / 2;
    if tag_height != 0 {
        let tag = fit(category, 22, max - 32);
        panel(canvas, [56, y, width(&tag, 22) + 32, 38], 18, false, false);
        draw(canvas, &tag, 72, y + 27, 22, [185, 192, 212]);
        y += tag_height;
    }
    for row in rows {
        draw(canvas, &row, 56, y + px * 9 / 10, px, TEXT);
        y += step;
    }
    for line in meta {
        draw(canvas, &line, 56, y + 38, 26, MUTED);
        y += 30;
    }
}
fn street(canvas: &mut RgbImage, map: RgbImage, place: &str) {
    for (x, y, p) in map.enumerate_pixels() {
        if rounded(map.width(), map.height(), 24, x, y) {
            canvas.put_pixel(720 + x, 40 + y, *p);
        }
    }
    if !place.is_empty() {
        let label = fit(place, 22, 380);
        panel(
            canvas,
            [736, 56, width(&label, 22) + 28, 39],
            10,
            true,
            false,
        );
        draw(canvas, &label, 750, 83, 22, WHITE);
    }
    panel(canvas, [873, 554, 269, 28], 6, true, false);
    draw(canvas, "© OpenStreetMap contributors", 884, 574, 16, WHITE);
}

pub(super) fn render(
    pin: &Pin,
    now: i64,
    background: Option<RgbImage>,
    map: Option<RgbImage>,
) -> RgbImage {
    static LOGO: LazyLock<image::RgbaImage> =
        LazyLock::new(|| brand::mark(44, 1., false, false).expect("bundled Chronopin logo"));
    let mut canvas = if let Some(mut bg) = background {
        for (x, _, pixel) in bg.enumerate_pixels_mut() {
            let t = x as f32 / W as f32;
            let show = if t < 0.45 {
                0.05 + 0.10 * t / 0.45
            } else {
                0.15 + 0.20 * (t - 0.45) / 0.55
            };
            for (v, tint) in pixel.0.iter_mut().zip([11., 13., 18.]) {
                *v = (*v as f32 * show + tint * (1. - show)).round() as u8;
            }
        }
        bg
    } else {
        RgbImage::from_fn(W, H, |x, y| {
            let t = (x + y) as f32 / (W + H) as f32;
            Rgb([
                (20. - t * 6.) as u8,
                (26. - t * 8.) as u8,
                (43. - t * 11.) as u8,
            ])
        })
    };
    overlay(&mut canvas, &LOGO, 56, 56);
    draw(&mut canvas, "Chronopin", 114, 89, 30, TEXT);
    if matches!(pin.lang, "" | "en") || local::draw(&mut canvas, pin, now, map.is_some()).is_none()
    {
        info(&mut canvas, pin, map.is_some());
        timing(&mut canvas, countdown(pin, now));
    }
    if let Some(tile) = map {
        street(&mut canvas, tile, &pin.place);
    }
    canvas
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hourly_countdown_states() {
        let mut pin = Pin {
            start: Some(90000),
            ..Pin::default()
        };
        assert_eq!(countdown(&pin, 0), Countdown::Future(25, false));
        pin.status = "estimated".into();
        assert_eq!(countdown(&pin, 0), Countdown::Future(25, true));
        assert_eq!(countdown(&pin, 90000), Countdown::Live);
        assert_eq!(countdown(&pin, 100801), Countdown::Past(1));
        pin.status = "cancelled".into();
        assert_eq!(countdown(&pin, 100801), Countdown::Cancelled);
    }
    #[test]
    fn tall_map_keeps_long_labels_inside_card() {
        let pin = Pin {
            title: "W".repeat(110),
            category: "X".repeat(120),
            place: "long place ".repeat(32),
            ..Pin::default()
        };
        let card = render(
            &pin,
            0,
            None,
            Some(RgbImage::from_pixel(440, 550, Rgb(WHITE))),
        );
        assert_eq!(card.get_pixel(940, 315).0, WHITE);
        assert_ne!(card.get_pixel(720, 40).0, WHITE);
        assert_eq!(card.get_pixel(940, 589).0, WHITE);
        assert!(width(&fit(&pin.place, 22, 380), 22) <= 380);
    }
}

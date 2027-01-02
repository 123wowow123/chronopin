use super::*;
mod local;
use ab_glyph::{Font, ScaleFont};
use lettering::{FONT, draw_at};

const TEXT: [u8; 3] = [237; 3];
const MUTED: [u8; 3] = [193, 202, 223];

// The same 1200×630 JPEG is displayed full-width or cropped centrally.
// A 4:5 crop leaves 504px. Keep 16px of padding inside it on both sides.
const CONTENT: u32 = H * 4 / 5 - 32;
const LEFT: u32 = (W - CONTENT) / 2;
const MAP_W: u32 = 252;
const MAP_H: u32 = 158;
const FOOTER: u32 = 428;
const TOP: u32 = 100;
const BODY_H: u32 = FOOTER - TOP - 18;

fn timer_bounds(has_map: bool) -> (u32, u32) {
    (
        LEFT,
        if has_map {
            CONTENT - MAP_W - 20
        } else {
            CONTENT
        },
    )
}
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

fn countdown(pin: &Pin, now: i64) -> Countdown {
    share_time(pin.start, pin.end, &pin.status, now)
}

fn centered(
    canvas: &mut RgbImage,
    area: (u32, u32),
    text: &str,
    baseline: u32,
    mut px: u32,
    color: [u8; 3],
) {
    let (left, available) = area;
    while width(text, px) > available && px > 1 {
        px -= 1;
    }
    draw(
        canvas,
        text,
        left + available.saturating_sub(width(text, px)) / 2,
        baseline,
        px,
        color,
    )
}

fn tile(canvas: &mut RgbImage, area: (u32, u32), y: u32, n: &str, unit: &str) {
    let (x, w) = area;
    panel(canvas, [x, y, w, 104], 16, false, true);
    let inner = (x + 10, w - 20);
    centered(canvas, inner, n, y + 61, 50, TEXT);
    centered(canvas, inner, unit, y + 88, 18, MUTED);
}
fn timing(canvas: &mut RgbImage, state: Countdown, has_map: bool) {
    let area = timer_bounds(has_map);
    let mid = FOOTER + MAP_H / 2;
    match state {
        Countdown::Cancelled => centered(canvas, area, "● Cancelled", mid + 10, 32, CORAL),
        Countdown::Live => centered(
            canvas,
            area,
            "● Happening now",
            mid + 10,
            32,
            [61, 220, 151],
        ),
        Countdown::Past(days) => {
            tile(
                canvas,
                (area.0 + (area.1 - 156) / 2, 156),
                mid - 52,
                &days.to_string(),
                if days == 1 { "DAY AGO" } else { "DAYS AGO" },
            );
        }
        Countdown::Future(hours, predicted) => {
            let w = ((area.1 - 12) / 2).min(124);
            let x = area.0 + (area.1 - (2 * w + 12)) / 2;
            let y = if predicted { mid - 70 } else { mid - 52 };
            tile(canvas, (x, w), y, &(hours / 24).to_string(), "DAYS");
            tile(
                canvas,
                (x + w + 12, w),
                y,
                &format!("{:02}", hours % 24),
                "HRS",
            );
            if predicted {
                centered(canvas, area, "Predicted", y + 136, 22, [203, 167, 255]);
            }
        }
        Countdown::Undated => {}
    }
}
fn info(canvas: &mut RgbImage, pin: &Pin) {
    let max = CONTENT;
    let date = pin
        .start
        .and_then(|start| chrono::DateTime::from_timestamp(start, 0))
        .map(|date| date.format("%b %-d, %Y").to_string())
        .unwrap_or_default();
    let meta = [date.as_str(), &pin.company, &pin.place]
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
        let mut rows = lines(&pin.title, px, max);
        let step = px * 112 / 100;
        let limit = ((BODY_H - tag_height - meta_height) / step) as usize;
        if rows.len() <= limit || px <= 30 {
            if rows.len() > limit {
                rows[limit - 1] = fit(&rows[limit - 1..].join(" "), px, max);
                rows.truncate(limit);
            }
            let height = tag_height + step * rows.len() as u32 + meta_height;
            break (rows, step, height);
        }
        px -= 2;
    };
    let mut y = TOP + (BODY_H - height) / 2;
    if tag_height != 0 {
        let tag = fit(category, 22, max - 32);
        let w = width(&tag, 22) + 32;
        panel(canvas, [(W - w) / 2, y, w, 38], 18, false, false);
        centered(canvas, (LEFT, CONTENT), &tag, y + 27, 22, MUTED);
        y += tag_height;
    }
    for row in rows {
        centered(canvas, (LEFT, CONTENT), &row, y + px * 9 / 10, px, TEXT);
        y += step;
    }
    for line in meta {
        centered(canvas, (LEFT, CONTENT), &line, y + 38, 26, MUTED);
        y += 30;
    }
}
fn street(canvas: &mut RgbImage, map: RgbImage, dated: bool) {
    let left = if dated {
        LEFT + CONTENT - MAP_W
    } else {
        (W - MAP_W) / 2
    };
    // Crop the cached street layer around its marker at native resolution.
    let cx = (map.width() - MAP_W) / 2;
    let cy = (map.height() - MAP_H) / 2;
    for x in 0..MAP_W {
        for y in 0..MAP_H {
            if rounded(MAP_W, MAP_H, 16, x, y) {
                canvas.put_pixel(left + x, FOOTER + y, *map.get_pixel(cx + x, cy + y));
            }
        }
    }
    let y = FOOTER + MAP_H - 30;
    panel(canvas, [left + 6, y, MAP_W - 12, 24], 6, true, false);
    centered(
        canvas,
        (left + 10, MAP_W - 20),
        "© OpenStreetMap contributors",
        y + 17,
        15,
        WHITE,
    );
}

fn backdrop(background: Option<RgbImage>) -> RgbImage {
    if let Some(mut bg) = background {
        for (x, _, pixel) in bg.enumerate_pixels_mut() {
            // Let the collage show on the wings while maintaining strong
            // contrast for text, even against a white source photograph.
            let t = x.abs_diff(W / 2).saturating_sub(CONTENT / 2) as f32 / LEFT as f32;
            let show = 0.13 + 0.53 * t * t * (3. - 2. * t);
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
    }
}

pub(super) fn render(
    pin: &Pin,
    now: i64,
    background: Option<RgbImage>,
    map: Option<RgbImage>,
) -> RgbImage {
    static LOGO: LazyLock<image::RgbaImage> =
        LazyLock::new(|| brand::mark(44, 1., false, false).expect("bundled Chronopin logo"));
    let mut canvas = backdrop(background);
    let logo_x = (W - 58 - width("Chronopin", 30)) / 2;
    overlay(&mut canvas, &LOGO, logo_x, 36);
    draw(&mut canvas, "Chronopin", logo_x + 58, 69, 30, TEXT);
    if matches!(pin.lang, "" | "en") || local::draw(&mut canvas, pin, now, map.is_some()).is_none()
    {
        info(&mut canvas, pin);
        timing(&mut canvas, countdown(pin, now), map.is_some());
    }
    if let Some(tile) = map {
        street(
            &mut canvas,
            tile,
            pin.start.is_some() || pin.status == "cancelled",
        );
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
    fn square_and_portrait_crops_keep_all_content_and_map_marker() {
        let pin = Pin {
            title: "W".repeat(110),
            category: "X".repeat(120),
            place: "long place ".repeat(32),
            start: Some(2_000_000_000),
            status: "estimated".into(),
            ..Pin::default()
        };
        let mut map = RgbImage::from_pixel(440, 550, Rgb(WHITE));
        map.put_pixel(220, 275, Rgb(CORAL));
        let card = render(&pin, 0, None, Some(map));
        let blank = backdrop(None);
        let marker_x = LEFT + CONTENT - MAP_W / 2;
        assert_eq!(card.get_pixel(marker_x, FOOTER + MAP_H / 2).0, CORAL);
        assert_eq!(card.get_pixel(marker_x, FOOTER + MAP_H / 2 - 1).0, WHITE);
        for crop in [H, H * 4 / 5] {
            let inset = (W - crop) / 2;
            for (x, y, p) in card.enumerate_pixels() {
                if x < inset || x >= W - inset {
                    assert_eq!(p, blank.get_pixel(x, y), "foreground clipped at {x},{y}");
                }
            }
            for (top, bottom, right) in [
                (36, 80, W - inset),
                (TOP + 54, FOOTER - 86, W - inset),
                (FOOTER, FOOTER + MAP_H, LEFT + timer_bounds(true).1),
            ] {
                assert!(
                    (top..bottom).any(|y| (inset..right).any(|x| card.get_pixel(x, y)[0] > 200))
                );
            }
        }
    }
}

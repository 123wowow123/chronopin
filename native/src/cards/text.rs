use super::*;
use std::{fs, process::Command};

pub(super) fn raster(
    lang: &str,
    markup: &str,
    center: bool,
    w: u32,
    h: u32,
) -> Option<image::RgbaImage> {
    let dir = std::env::temp_dir().join(format!("chronopin-{:032x}", rand::random::<u128>()));
    fs::create_dir(&dir).ok()?;
    let file = dir.join("text.png");
    let result = Command::new("pango-view")
        .env("LC_ALL", "C.UTF-8")
        .args([
            "--no-display",
            "--pixels",
            "--margin=0",
            "--background=transparent",
            "--markup",
            "--wrap=word-char",
            "--spacing=6",
        ])
        .arg(if center {
            "--align=center"
        } else {
            "--align=left"
        })
        .arg(format!("--language={lang}"))
        .arg(format!("--width={w}"))
        .arg(format!("--text={markup}"))
        .arg("--output")
        .arg(&file)
        .status()
        .ok()
        .filter(|s| s.success())
        .and_then(|_| image::open(&file).ok());
    let _ = fs::remove_file(&file);
    let _ = fs::remove_dir(dir);
    let image = result?;
    Some(if image.height() > h || image.width() > w {
        image.resize(w, h, FilterType::Triangle).to_rgba8()
    } else {
        image.to_rgba8()
    })
}

pub(super) fn title(canvas: &mut RgbImage, lang: &str, text: &str, y: u32, center: bool) -> bool {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = clean.chars().take(110).collect::<String>();
    let size = if clean.chars().count() > 40 { 48 } else { 58 };
    let markup = format!(
        "<span font_desc='Sans Bold {size}' foreground='#ffffff'>{}</span>",
        html_escape::encode_text(&clean)
    );
    let Some(image) = raster(lang, &markup, center, 1020, 154) else {
        return false;
    };
    let x = if center { (W - image.width()) / 2 } else { 90 };
    overlay(canvas, &image, x, y + (154 - image.height()) / 2);
    true
}

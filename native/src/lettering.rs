use ab_glyph::{Font, FontRef, ScaleFont, VariableFont, point};
use image::RgbImage;
use std::sync::LazyLock;
pub(crate) static FONT: LazyLock<FontRef> = LazyLock::new(|| {
    let mut f = FontRef::try_from_slice(include_bytes!("../static/fonts/IBMPlexSans.ttf")).unwrap();
    f.set_variation(b"wght", 650.);
    f
});
fn ink(canvas: &mut RgbImage, x: u32, y: u32, color: [u8; 3], alpha: f32) {
    if let Some(px) = canvas.get_pixel_mut_checked(x, y) {
        for (p, v) in px.0.iter_mut().zip(color) {
            *p = (*p as f32 * (1. - alpha) + v as f32 * alpha).round() as u8
        }
    }
}
pub(crate) fn draw_at(
    canvas: &mut RgbImage,
    s: &str,
    mut x: f32,
    y: i32,
    size: f32,
    color: [u8; 3],
) {
    let f = FONT.as_scaled(size);
    for c in s.chars() {
        let id = f.glyph_id(c);
        if let Some(g) = FONT.outline_glyph(id.with_scale_and_position(size, point(x, y as f32))) {
            let b = g.px_bounds();
            g.draw(|i, j, a| {
                ink(
                    canvas,
                    (b.min.x as i32 + i as i32) as u32,
                    (b.min.y as i32 + j as i32) as u32,
                    color,
                    a,
                )
            });
        }
        x += f.h_advance(id)
    }
}

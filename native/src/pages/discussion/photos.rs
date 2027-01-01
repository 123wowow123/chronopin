//! Region labels always refer to the full, uncropped photo. Only the thumbnail
//! grid is cropped. Keep photo names as escaped text, never as CSS or markup.
use super::*;

pub(super) fn picker(out: &mut String, pin: i32, names: &[String]) {
    let _ = write!(
        out,
        r#"<button type="button" class="photo-primary" data-pick-photos disabled>Add photos</button>
    <input type="file" id="reader-files" multiple accept="image/*" hidden aria-label="Add photos">
    </div><div class="reader-content">
    <form data-request="photo" method="post" action="/api/pins/{pin}/photos" enctype="multipart/form-data" hidden>
    <fieldset>
    <div class="photo-choices"></div>
    <label>Rate what this photo shows<input type="number" name="stars" min="1" max="5"></label>"#
    );
    if !names.is_empty() {
        out.push_str(r#"<div class="photo-markup">
        <strong>Tag menu items</strong>
        <p data-tag-many hidden>Tag each photo on its own: choose a single photo to mark menu items.</p>
        <div data-region-editor>
        <p>Drag over the photo to mark a dish, then choose which menu item it is.</p>
        <div class="photo-stage" tabindex="0" role="group" aria-label="Tag menu items" aria-describedby="photo-keys">
        <img draggable="false" alt="Selected photo">
        <div class="photo-regions"></div>
        <span class="photo-draft" hidden></span>
        </div>
        <p id="photo-keys">Use the arrow keys to move a box. Hold Shift to resize it. Press Enter to choose a dish.</p>
        <div class="photo-tag-actions" hidden>
        <select aria-label="Choose a menu item"><option value="">Choose a menu item</option>"#);
        for item in names {
            let _ = write!(
                out,
                r#"<option data-tag value="{0}">{0}</option>"#,
                esc(item)
            );
        }
        out.push_str(
            r#"</select>
        <button type="button" class="photo-primary" data-tag-add disabled>Add tag</button>
        <button type="button" data-tag-cancel>Cancel</button></div>
        <ul class="photo-tag-list"></ul></div></div>"#,
        );
    }
    out.push_str(r#"<label>Caption (optional)<input type="text" name="caption" maxlength="200" placeholder="What does it show?"></label>
        <div class="photo-submit"><button class="photo-primary" type="submit">Upload photo</button>
        <button type="button" data-photo-cancel>Cancel</button></div>
        </fieldset></form>
        <p role="status" class="photo-status"></p>"#);
}

pub(super) fn stage(out: &mut String, src: &str, alt: &str, p: &Value) {
    let _ = write!(
        out,
        r#"<div class="reader-image"><div class="photo-stage"><img loading="lazy" src="{}" alt="{}">"#,
        esc(src),
        esc(alt)
    );
    let mut dishes = Vec::new();
    for tag in items(p, "tags").iter().take(12) {
        let item = field(tag, "item").trim();
        let (Some(x), Some(y), Some(w), Some(h)) = (
            tag["x"].as_f64(),
            tag["y"].as_f64(),
            tag["w"].as_f64(),
            tag["h"].as_f64(),
        ) else {
            continue;
        };
        if item.is_empty()
            || item.encode_utf16().count() > 120
            || x < 0.
            || y < 0.
            || w < 0.02
            || h < 0.02
            || x + w > 1.0001
            || y + h > 1.0001
        {
            continue;
        }
        if !dishes.contains(&item) {
            dishes.push(item);
        }
        let _ = write!(
            out,
            r#"<span class="photo-tag" aria-hidden="true" style="left:{:.2}%;top:{:.2}%;width:{:.2}%;height:{:.2}%" data-right="{}" data-bottom="{}"><span>{}</span></span>"#,
            x * 100.,
            y * 100.,
            w.min(1. - x) * 100.,
            h.min(1. - y) * 100.,
            x + w / 2. > 0.5,
            y + h > 0.85,
            esc(item)
        );
    }
    out.push_str("</div></div>");
    if !dishes.is_empty() {
        let _ = write!(
            out,
            r#"<p class="photo-dishes">Tagged: <span>{}</span></p>"#,
            esc(&dishes.join(", "))
        );
    }
    if let Some(stars) = p["stars"].as_u64().filter(|n| (1..=5).contains(n)) {
        let _ = write!(
            out,
            r#"<span class="photo-rating" aria-label="{stars}/5">{}</span>"#,
            "★".repeat(stars as usize)
        );
    }
}

pub(super) fn review_dialog(out: &mut String, pin: i32, root: &str, login: Option<&str>) {
    let _ = write!(
        out,
        r#"<dialog id="dish-reviews" aria-labelledby="dish-review-name" data-pin="{pin}" data-images="{}">
    <div class="dish-review-header"><div><small>On the menu</small><h2 id="dish-review-name"></h2></div>
    <button aria-label="Close reviews" type="button" data-close-dish>×</button></div>
    <div class="dish-review-columns">
    <div><div data-dish-gallery tabindex="0" aria-label="Dish photos"></div>
    <div class="dish-image-controls" hidden>
    <button type="button" data-slide="-1" aria-label="Previous photo">‹</button><span role="status"></span>
    <button type="button" data-slide="1" aria-label="Next photo">›</button>
    </div>
    <nav aria-label="Menu items"><button type="button" aria-label="Previous dish" data-step="-1">‹ Previous</button><button type="button" aria-label="Next dish" data-step="1">Next ›</button></nav>
    </div>
    <div><div data-external-reviews></div><h3>Reviews</h3><p data-dish-score></p><div data-review-reader></div><div data-review-list></div></div>
    </div>"#,
        esc(root)
    );
    if let Some(url) = login {
        let _ = write!(out, r#"<a href="{}">Log in to rate this</a>"#, esc(url));
    } else {
        out.push_str(r#"<template data-dish-editor>
        <form method="post" enctype="multipart/form-data">
        <label>Your rating<input name="stars" type="number" min="1" max="5" required></label>
        <label>Comment (optional)<textarea name="comment" rows="3" maxlength="1000" placeholder="What did you think?"></textarea></label>
        <label>Add photos (up to five in total)<input type="file" name="photos" multiple accept="image/*"></label>
        <div class="review-attachments"></div>
        <button type="submit" class="photo-primary">Post review</button>
        <button type="button" data-remove-review>Remove my review</button><span role="status"></span>
        </form></template>"#);
    }
    out.push_str("</dialog>");
}

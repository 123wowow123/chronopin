use super::*;
pub(super) mod menus;
use crate::{
    api::public::{COMMENTS, PHOTOS, REVIEWS},
    db_error,
};
use std::sync::LazyLock;

// Reuse the API's hidden-content and viewer projections. One round trip
// fetches all sections, including whether the viewer may moderate replies.
static SQL: LazyLock<String> = LazyLock::new(|| {
    let analytics = analytics::projection();
    let thread = threads::SUMMARY;
    let comments = COMMENTS.replace("$2", "NULLIF($2,0)").replace("$3", "10");
    let reviews = REVIEWS.replace("$3", "''");
    format!(
        r#"SELECT
        (SELECT json_agg(c) FROM ({comments}) c),
        (SELECT json_agg(p) FROM ({PHOTOS}) p),
        (SELECT json_agg(r) FROM ({reviews}) r),
        EXISTS(SELECT FROM "User" WHERE id=$2 AND role='admin' AND "utcDeletedDateTime" IS NULL),
        jsonb_build_object(
          'analytics',{analytics},
          'thread',{thread},
          'siteShape',EXISTS(SELECT FROM "PinSiteShape" WHERE "pinId"=$1),
          'hide',(SELECT value->'enabled' FROM "AppSetting" WHERE key='hideThinPins'),
          'config',(SELECT value FROM "AppSetting" WHERE key='multilingual'),
          'chars',(SELECT "textLength" FROM "PinSearchQuality" WHERE "pinId"=$1),
          'sources',(SELECT "sourceCount" FROM "PinSearchQuality" WHERE "pinId"=$1),
          'translations',ARRAY(SELECT locale::text FROM "PinTranslation" WHERE "pinId"=$1 AND btrim(title)<>'')),
        (SELECT profile->'menu' FROM "RestaurantContent" WHERE enabled AND "sourceKey"=$3::text),
        (SELECT profile FROM "RestaurantSpecialVenue" WHERE enabled AND "sourceKey"=$3::text)"#
    )
});

fn controls(endpoint: &str, item: &Value, photo: bool, viewer: i32, admin: bool) -> String {
    let mut out = String::new();
    let mine = item["userId"] == viewer || item["mine"] == true;
    if photo {
        out.push_str(r#"<span class="photo-counts" aria-live="polite">"#);
    }
    if let Some(counts) = item["reactions"].as_object() {
        for (key, n) in counts {
            let _ = write!(
                out,
                "<small>{} {} </small>",
                esc(key),
                n.as_i64().unwrap_or_default()
            );
        }
    }
    if photo {
        out.push_str("</span>");
    }
    if viewer == 0 {
        return out;
    }
    if item["hidden"] != true {
        let _ = write!(
            out,
            r#"<form action="{endpoint}/reaction" method="post" data-method="PUT" data-request="reaction"><label>Reaction<select name="reaction"><option value="">None</option>"#
        );
        for reaction in ["like", "love", "haha", "wow", "sad", "angry"] {
            let selected = if item["myReaction"] == reaction {
                " selected"
            } else {
                ""
            };
            let _ = write!(out, "<option{selected}>{reaction}</option>");
        }
        out.push_str(
            r#"</select></label><button disabled>Apply</button><span role="status"></span></form>"#,
        );
    }
    if mine || admin {
        let label = if photo { "photo" } else { "comment" };
        let _ = write!(
            out,
            r#"<form method="post" action="{endpoint}" data-method="DELETE" data-request="remove"><button disabled>Delete {label}</button><span role="status"></span></form>"#
        );
    } else if photo {
        if item["flagged"] == true {
            out.push_str("<small>Flagged</small>");
        } else {
            let n = id(item);
            let _ = write!(
                out,
                r#"<button class="photo-flag" type="button" aria-controls="flag-{n}" aria-haspopup="menu" aria-expanded="false">Flag this photo</button><div role="menu" aria-label="What is wrong with it?" id="flag-{n}" hidden><p>What is wrong with it?</p>"#
            );
            for (reason, label) in [
                ("wrong", "Not this place or thing"),
                ("inappropriate", "Inappropriate"),
                ("spam", "Spam or advert"),
                ("private", "Shows a person or private information"),
                ("other", "Something else"),
            ] {
                let _ = write!(
                    out,
                    r#"<button type="button" role="menuitem" data-reason="{reason}">{label}</button>"#
                );
            }
            out.push_str("</div>");
        }
    } else if item["flagged"] != true {
        let (suffix, reasons) = ("report", "spam harassment misleading other");
        let _ = write!(
            out,
            r#"<details><summary>Report</summary><form method="post" action="{endpoint}/{suffix}" data-request="report"><label>Reason<select name="reason">"#
        );
        for reason in reasons.split_whitespace() {
            let _ = write!(out, "<option>{reason}</option>");
        }
        out.push_str(r#"</select></label><button disabled>Submit report</button><span role="status"></span></form></details>"#);
    }
    out
}

fn comments(pin: i32, viewer: i32, admin: bool, rows: &Value) -> String {
    let mut html = String::from(r#"<section id="comments"><h2>Comments</h2>"#);
    if viewer > 0 {
        let _ = write!(
            html,
            r#"<form action="/api/pins/{pin}/comment" method="post" data-request="comment"><label>Add a comment<textarea required name="text" rows="3"></textarea></label><button disabled>Post comment</button><span role="status"></span></form>"#
        );
    } else {
        let _ = write!(
            html,
            r#"<p><a href="/login?redirect=%2Fpin%2F{pin}%23comments">Sign in</a> to comment or add a review.</p>"#
        );
    }
    for c in rows.as_array().into_iter().flatten() {
        let n = id(c);
        let _ = write!(
            html,
            r#"<article id="comment-{n}"><strong>{}</strong> <time>{}</time>"#,
            esc(field(c, "userName")),
            esc(field(c, "utcCreatedDateTime")
                .split('T')
                .next()
                .unwrap_or(""))
        );
        let owner = c["userId"].as_i64().unwrap_or_default();
        let delete = admin || owner == i64::from(viewer);
        let visible = c["hidden"] != true;
        let can_block = owner > 0 && owner != i64::from(viewer);
        if viewer > 0 && (visible || delete) {
            let _ = write!(
                html,
                r#"<span class="comment-actions" data-comment-pin="{pin}" data-comment-id="{n}" data-author-id="{owner}" data-can-block="{can_block}" data-author-name="{}" data-can-delete="{delete}" data-reportable="{visible}" hidden>"#,
                esc(field(c, "userName"))
            );
            if visible {
                let _ = write!(
                    html,
                    r#"<button type="button" class="comment-react" aria-label="Choose a reaction" title="Choose a reaction" aria-expanded="false" data-mine="{}"><svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="9"/><path d="M8 14q4 5 8 0M9 9h.1M15 9h.1"/></svg></button>"#,
                    esc(field(c, "myReaction"))
                );
            }
            let _ = write!(
                html,
                r#"<button type="button" class="comment-menu" aria-label="More actions" title="More actions" aria-haspopup="menu" aria-expanded="false">{}</button></span>"#,
                pin_card::dots()
            );
        }
        if let Some(parent) = c["parentCommentId"].as_i64() {
            let _ = write!(html, r##" <a href="#comment-{parent}">Parent comment</a>"##);
        }
        if c["hidden"] == true {
            html.push_str("<p>Comment hidden.</p>");
        } else {
            let _ = write!(html, "<p>{}</p>", esc(field(c, "text")));
            if viewer > 0 {
                let _ = write!(
                    html,
                    r#"<details><summary>Reply</summary><form method="post" action="/api/pins/{pin}/comment" data-request="comment">
                    <input type="hidden" name="parentCommentId" value="{n}"><label>Reply<textarea name="text" rows="2" required></textarea></label><button disabled>Post reply</button><span role="status"></span></form></details>"#
                );
            }
        }
        html.push_str(r#"<div class="comment-fallback">"#);
        html.push_str(&controls(
            &format!("/api/pins/{pin}/comment/{n}"),
            c,
            false,
            viewer,
            admin,
        ));
        html.push_str("</div></article>");
    }
    html.push_str("</section>");
    html
}

fn gallery(pin: i32, viewer: i32, admin: bool, rows: &Value) -> String {
    let mut html = String::from(r#"<section id="photos"><h2>Reader photos</h2>"#);
    if viewer > 0 {
        let _ = write!(
            html,
            r#"<details><summary>Add a photo</summary><form method="post" action="/api/pins/{pin}/photos" data-request="photo">
            <label>Photo<input type="file" name="file" required accept="image/*"></label>
            <label>Caption<input type="text" name="caption" maxlength="200"></label>
            <label>Stars<input type="number" name="stars" min="1" max="5"></label>
            <button disabled>Upload</button><span role="status"></span></form></details>"#
        );
    } else if rows.is_null() {
        return String::new();
    }
    for p in rows.as_array().into_iter().flatten() {
        if p["hidden"] == true && p["mine"] != true {
            continue;
        }
        let Some(url) = image_url(&json!({"thumbName":p["blobName"]})) else {
            continue;
        };
        let caption = esc(field(p, "caption"));
        let photo = id(p);
        let alt = if caption.is_empty() {
            format!("Photo by {}", esc(field(p, "userName")))
        } else {
            caption.clone()
        };
        let _ = write!(
            html,
            r#"<article data-photo-endpoint="pins/{pin}/photos/{photo}"><img loading="lazy" src="{}" alt="{alt}"><strong>{}</strong><p>{caption}</p>"#,
            esc(&url),
            esc(field(p, "userName"))
        );
        if p["hidden"] == true {
            html.push_str("<small>Hidden from other readers</small>");
        }
        html.push_str(&controls(
            &format!("/api/pins/{pin}/photos/{}", id(p)),
            p,
            true,
            viewer,
            admin,
        ));
        html.push_str("</article>");
    }
    html.push_str("</section>");
    html
}

fn reviews(pin: i32, viewer: i32, rows: &Value) -> String {
    if rows.is_null() && viewer == 0 {
        return String::new();
    }
    let mut html = String::from(r#"<section id="reviews"><h2>Reviews</h2>"#);
    let mut own = &Value::Null;
    for review in rows.as_array().into_iter().flatten() {
        if review["mine"] == true {
            own = review;
        }
        let _ = write!(
            html,
            "<article><strong>{} · {}/5</strong><p>{}</p></article>",
            esc(field(review, "userName")),
            review["stars"].as_i64().unwrap_or_default(),
            esc(field(review, "comment"))
        );
    }
    if viewer > 0 {
        let _ = write!(
            html,
            r#"<details><summary>Review this pin</summary><form method="post" action="/api/pins/{pin}/reviews" data-request="review" data-method="PUT">
            <label>Stars<input required name="stars" type="number" min="1" max="5" value="{}"></label>
            <label>Your review<textarea name="comment" rows="3" maxlength="1000">{}</textarea></label><label>Add photos (up to five in total)<input type="file" name="photos" multiple accept="image/png,image/jpeg,image/webp"></label><button disabled>Save review</button><span role="status"></span></form>"#,
            own["stars"]
                .as_u64()
                .map(|s| s.to_string())
                .unwrap_or_default(),
            esc(field(own, "comment"))
        );
        if !own.is_null() {
            let _ = write!(
                html,
                r#"<form method="post" action="/api/pins/{pin}/reviews" data-request="remove" data-method="DELETE"><button disabled>Delete review</button><span role="status"></span></form>"#
            );
        }
        html.push_str("</details>");
    }
    html.push_str("</section>");
    html
}
pub(super) async fn load(
    app: &App,
    pin: i32,
    viewer: i32,
    source: &str,
) -> Result<(bool, String, Value)> {
    let db = app.db().await?;
    let stmt = db.prepare_cached(SQL.as_str()).await.map_err(db_error)?;
    let row = db
        .query_one(
            &stmt,
            &[&pin, &viewer, &crate::admin_reads::source_key(source)],
        )
        .await
        .map_err(db_error)?;
    let data = |i: usize| row.get::<_, Option<Value>>(i).unwrap_or_default();
    let admin = row.get::<_, bool>(3);
    let mut html = String::from(r#"<div class="discussion">"#);
    menus::pin(&mut html, &data(5), &data(6));
    html.push_str(&comments(pin, viewer, admin, &data(0)));
    html.push_str(&reviews(pin, viewer, &data(2)));
    html.push_str(&gallery(pin, viewer, admin, &data(1)));
    if viewer > 0 {
        html.push_str(r#"<script defer src="/assets/forms.js"></script>"#);
    }
    html.push_str("</div>");
    Ok((admin, html, data(4)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reader_photo_menus_follow_the_viewer_permissions() {
        let mut photo =
            json!([{"id":7,"blobName":"reader.png","userId":6,"userName":"Sam","caption":"<bad>"}]);
        let menu = gallery(19, 3, false, &photo);
        assert_eq!(menu.matches("data-reason=").count(), 5);
        assert!(menu.contains("pins/19/photos/7") && !menu.contains("<bad>"));
        for viewer in [0, 6] {
            assert!(!gallery(19, viewer, false, &photo).contains("photo-flag"));
        }
        assert!(gallery(19, 6, false, &photo).contains("Delete photo"));
        photo[0]["flagged"] = json!(true);
        assert!(!gallery(19, 3, false, &photo).contains("photo-flag"));
    }
    #[test]
    fn moderation_and_escaping() {
        let data = json!([{"id":3,"text":"<script>bad</script>","userId":6},{"id":4,"text":"secret","hidden":true,"userId":12}]);
        let html = comments(4, 7, false, &data);
        assert!(
            !html.contains("secret")
                && !html.contains("<script>")
                && !html.contains("Delete comment")
        );
        assert!(html.contains("Post reply"));
        assert!(html.contains(r#"data-can-delete="false" data-reportable="true""#));
        assert_eq!(html.matches("class=\"comment-menu\"").count(), 1);
        assert!(!comments(4, 0, false, &data).contains("comment-menu"));
        assert!(comments(4, 7, true, &data).contains("Delete comment"));
        assert!(!comments(4, 0, false, &data).contains("<form"));
        let photo = json!([{"blobName":"hidden.jpg","hidden":true,"mine":false}]);
        assert!(!gallery(4, 7, false, &photo).contains("hidden.jpg"));
    }
}

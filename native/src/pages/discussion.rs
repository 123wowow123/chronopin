use super::*;
mod duplicates;
pub(super) mod menus;
mod photos;
mod updates;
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
    let updates = updates::SQL;
    let duplicates = duplicates::SQL;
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
          'reviewable',EXISTS(SELECT FROM "PinTag" WHERE "pinId"=$1 AND kind='category'
            AND name IN ('Food','Travel','Retail','Electronics','Automotive','Music','Audio','Fashion','Gaming','Tabletop')),
          'thread',{thread},
          'duplicates',{duplicates},
          'translatedTitles',(SELECT jsonb_object_agg(locale::text,title) FROM "PinTranslation" WHERE "pinId"=$1 AND btrim(title)<>''),
          'siteShape',EXISTS(SELECT FROM "PinSiteShape" WHERE "pinId"=$1),
          'hide',(SELECT value->'enabled' FROM "AppSetting" WHERE key='hideThinPins'),
          'config',(SELECT value FROM "AppSetting" WHERE key='multilingual'),
          'chars',(SELECT "textLength" FROM "PinSearchQuality" WHERE "pinId"=$1),
          'sources',(SELECT "sourceCount" FROM "PinSearchQuality" WHERE "pinId"=$1),
          'translations',ARRAY(SELECT locale::text FROM "PinTranslation" WHERE "pinId"=$1 AND btrim(title)<>'')),
        (SELECT jsonb_build_object('menu', profile->'menu', 'details',profile->'details',
            'priceRange',profile->'tile'->'priceRange') FROM "RestaurantContent" WHERE enabled AND "sourceKey"=$3::text),
        (SELECT profile FROM "RestaurantSpecialVenue" WHERE enabled AND "sourceKey"=$3::text),
        (SELECT jsonb_object_agg(item,jsonb_build_object('average',average,'count',n)) FROM (
            SELECT r."menuItem" AS item, ROUND(AVG(r.stars)::numeric,1) AS average, count(*) AS n
            FROM "PinReview" r JOIN "User" u ON u.id=r."userId" AND u."utcDeletedDateTime" IS NULL
            WHERE r."pinId"=$1 AND r."utcDeletedDateTime" IS NULL
            GROUP BY r."menuItem") summaries),
        {updates}"#
    )
});

fn controls(endpoint: &str, item: &Value, photo: bool, viewer: i32, admin: bool) -> String {
    let mut out = String::new();
    let mine = item["userId"] == viewer || item["mine"] == true;
    if photo {
        let _ = write!(
            out,
            r#"<span class="photo-counts" aria-live="polite" data-counts="{}">"#,
            esc(&item["reactions"].to_string())
        );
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

fn gallery(pin: i32, viewer: i32, admin: bool, rows: &Value, names: &[String]) -> String {
    let mut html = String::from(
        r#"<section id="photos" aria-labelledby="photos-heading">
        <h2 id="photos-heading">User Photos</h2>
        <p class="reader-explainer">Photos from readers, kept apart from the pin's sourced media. Rate what you ate or saw, and on a restaurant pin tag the dishes right on your photo.</p>
        <dialog aria-label="User Photos" class="reader-library"><div class="reader-heading">
        <button type="button" data-reader-close aria-label="Close">×</button><strong>User Photos</strong>"#,
    );
    if viewer > 0 {
        photos::picker(&mut html, pin, names);
    } else {
        let sign_in = signin::link("/login", &format!("/pin/{pin}#add-photos"));
        let _ = write!(
            html,
            r#"<a class="photo-primary" href="{}">Add photos</a></div><div class="reader-content"><p>Log in to add a photo</p>"#,
            esc(&sign_in)
        );
    }
    html.push_str(r#"<div class="reader-library-grid"></div></div></dialog>"#);
    for p in rows.as_array().into_iter().flatten() {
        if p["hidden"] == true && p["mine"] != true {
            continue;
        }
        let Some(url) = image_url(&json!({"thumbName":p["blobName"]})) else {
            continue;
        };
        let caption = field(p, "caption");
        let photo = id(p);
        let alt = if caption.is_empty() {
            format!("Photo by {}", field(p, "userName"))
        } else {
            caption.to_string()
        };
        let _ = write!(
            html,
            r#"<article data-photo-endpoint="pins/{pin}/photos/{photo}" data-flagged="{}">"#,
            p["hidden"] == true
        );
        photos::stage(&mut html, &url, &alt, p);
        let _ = write!(
            html,
            r#"<strong class="reader-byline" data-total="{}">{}</strong><p>{}</p>"#,
            p["userPhotoCount"].as_u64().unwrap_or_default(),
            esc(field(p, "userName")),
            esc(caption)
        );
        if p["hidden"] == true {
            html.push_str(
                "<small>Hidden after flags and under review. Only you can see it.</small>",
            );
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

fn review_photos(out: &mut String, review: &Value, editing: bool) {
    out.push_str(if editing {
        r#"<div class="review-attachments">"#
    } else {
        r#"<div class="review-photos">"#
    });
    for p in items(review, "photos") {
        if p["hidden"] == true && review["mine"] != true {
            continue;
        }
        let Some(src) = image_url(&json!({"thumbName":p["blobName"]})) else {
            continue;
        };
        let src = esc(&src);
        let caption = match field(p, "caption") {
            "" => format!("Photo by {}", esc(field(review, "userName"))),
            c => esc(c),
        };
        if editing {
            let _ = write!(
                out,
                r#"<div data-attached="{}"><img src="{src}" loading="lazy" alt="{caption}"><button type="button" aria-label="Remove {caption}">×</button></div>"#,
                id(p)
            );
        } else {
            let _ = write!(
                out,
                r#"<a href="{src}" target="_blank" rel="noopener"><img src="{src}" loading="lazy" alt="{caption}"></a>"#
            );
        }
    }
    out.push_str("</div>");
}

fn reviews(pin: i32, viewer: i32, rows: &Value, summary: &Value, reviewable: bool) -> String {
    if rows.is_null() && viewer == 0 && !reviewable {
        return String::new();
    }
    let mut html = String::from(r#"<section id="reviews"><h2>Reviews</h2>"#);
    let lang = locale::current().unwrap_or("en");
    let count = summary["count"].as_u64().unwrap_or_default();
    let line = if count == 0 {
        locale::label(lang, "No reviews yet. Be the first to rate it.").to_owned()
    } else {
        let key = if count == 1 {
            "{average} from {count} review"
        } else {
            "{average} from {count} reviews"
        };
        locale::label(lang, key)
            .replace("{count}", &count.to_string())
            .replace(
                "{average}",
                &format!("{:.1}", summary["average"].as_f64().unwrap_or_default()),
            )
    };
    let _ = write!(
        html,
        r#"<p class="review-summary" data-average="{:.1}">{}</p>"#,
        summary["average"].as_f64().unwrap_or_default(),
        esc(&line)
    );
    let own = rows
        .as_array()
        .into_iter()
        .flatten()
        .find(|review| review["mine"] == true)
        .unwrap_or(&Value::Null);
    if viewer > 0 {
        let _ = write!(
            html,
            r#"<div class="review-editor"><form method="post" action="/api/pins/{pin}/reviews" data-request="review" data-method="PUT">
            <label>Your rating<input required name="stars" type="number" min="1" max="5" value="{}"></label>
            <label>{}<textarea name="comment" rows="3" maxlength="1000" placeholder="{}">{}</textarea></label><label>Add photos (up to five in total)<input type="file" name="photos" multiple accept="image/*"></label>"#,
            own["stars"]
                .as_u64()
                .map(|s| s.to_string())
                .unwrap_or_default(),
            esc(locale::label(lang, "Comment (optional)")),
            esc(locale::label(lang, "What did you think?")),
            esc(field(own, "comment"))
        );
        review_photos(&mut html, own, true);
        let submit = if own.is_null() {
            "Post review"
        } else {
            "Update review"
        };
        let _ = write!(
            html,
            r#"<button type="submit" disabled>{}</button><span role="status"></span></form>"#,
            esc(locale::label(lang, submit))
        );
        if !own.is_null() {
            let _ = write!(
                html,
                r#"<form method="post" action="/api/pins/{pin}/reviews" data-request="remove" data-method="DELETE"><button disabled>Remove my review</button><span role="status"></span></form>"#
            );
        }
        html.push_str("</div>");
    } else {
        let url = signin::link("/login", &format!("/pin/{pin}#reviews"));
        let _ = write!(
            html,
            r#"<a class="review-login" href="{}">Log in to rate this</a>"#,
            esc(&url)
        );
    }
    for review in rows.as_array().into_iter().flatten() {
        let stars = review["stars"].as_u64().unwrap_or_default().min(5);
        let date = esc(field(review, "utcUpdatedDateTime"));
        let _ = write!(
            html,
            r#"<article><div class="review-byline"><strong>{}</strong><span class="review-stars" aria-label="{stars}/5">{}</span><time datetime="{date}">{}</time></div><p>{}</p>"#,
            esc(if review["mine"] == true {
                locale::label(lang, "Your review")
            } else {
                field(review, "userName")
            }),
            "★".repeat(stars as usize),
            date.get(..10).unwrap_or(""),
            esc(field(review, "comment")),
            stars = stars,
            date = date
        );
        if !items(review, "photos").is_empty() {
            review_photos(&mut html, review, false);
            if items(review, "photos")
                .iter()
                .any(|pic| pic["hidden"] == true)
            {
                let _ = write!(
                    html,
                    "<small>{}</small>",
                    esc(locale::label(
                        lang,
                        "Hidden after flags and under review. Only you can see it."
                    ))
                );
            }
        }
        html.push_str("</article>");
    }
    html.push_str("</section>");
    html
}
pub(super) async fn load(
    app: &App,
    pin: i32,
    viewer: i32,
    source: &str,
    tz: Tz,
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
    let mut signals = data(4);
    signals["restaurant"] = data(5);
    signals["venue"] = data(6);
    let (names, has_items) = menus::dishes(&signals["restaurant"]["menu"], &signals["venue"]);
    let ratings = data(7);
    if has_items {
        if ratings.is_object() {
            let _ = write!(
                html,
                r#"<template data-rating-summary="{}"></template>"#,
                esc(&ratings.to_string())
            );
        }
        let root = image_url(&json!({"thumbName":"user-photo-"})).unwrap_or_default();
        let login =
            (viewer == 0).then(|| signin::link("/login", &format!("/pin/{pin}#restaurant-menu")));
        photos::review_dialog(&mut html, pin, &root, login.as_deref());
    }
    updates::render(&mut html, &data(8), tz, locale::current().unwrap_or("en"));
    duplicates::render(&mut html, &signals["duplicates"].take(), pin, tz);
    html.push_str(&reviews(
        pin,
        viewer,
        &data(2),
        &ratings[""],
        signals["reviewable"] == true,
    ));
    html.push_str(&gallery(pin, viewer, admin, &data(1), &names));
    html.push_str(&comments(pin, viewer, admin, &data(0)));
    if viewer > 0 || has_items {
        html.push_str(r#"<script defer src="/assets/forms.js"></script>"#);
    }
    html.push_str("</div>");
    Ok((admin, html, signals))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guest_ratings_link_back_to_reviewable_pins() {
        let empty = &Value::Null;
        assert!(reviews(42, 0, empty, empty, false).is_empty());
        let html = reviews(42, 0, empty, empty, true);
        assert!(html.contains("/login?redirect=%2Fpin%2F42%23reviews"));
        assert!(!html.contains("<form"));
    }

    #[test]
    fn menu_labels_and_photo_boxes_are_scoped_and_escaped() {
        let base = json!({"menus":[{"label":"Main","items":[{"name":"Old"}]}]});
        let venue = json!({"menus":[{"label":"Main","items":[{"name":"Soup & rice"},{"name":" Soup & rice "},{"name":"<img onerror=bad>"},{"name":"x".repeat(121)}]}]});
        let mut html = String::new();
        let (dishes, has_items) = menus::dishes(&base, &venue);
        assert!(has_items);
        menus::article(
            &mut html,
            &Value::Null,
            &json!({"restaurant":{"menu":base},"venue":venue}),
        );
        assert_eq!(dishes, ["Soup & rice", "<img onerror=bad>"]);
        assert!(!html.contains("Old") && !html.contains("<img onerror"));
        let photo = json!([{"id":4,"userId":5,"blobName":"dish.png","caption":"Lunch","tags":[
            {"item":"<img onerror=bad>","x":0.1,"y":0.2,"w":0.3,"h":0.4},
            {"item":"impossible","x":-1,"y":0.2,"w":0.3,"h":0.4}
        ]}]);
        let html = gallery(3, 5, false, &photo, &dishes);
        assert_eq!(html.matches("<option data-tag").count(), 2);
        assert!(html.contains("left:10.00%;top:20.00%;width:30.00%;height:40.00%"));
        assert!(!html.contains("<img onerror") && !html.contains("impossible"));
        let guest = gallery(3, 0, false, &photo, &dishes);
        assert!(
            guest.contains("photo-tag")
                && !guest.contains("data-pick-photos")
                && !guest.contains("reader-files")
        );
        assert!(!gallery(3, 5, false, &photo, &[]).contains("data-region-editor"));
    }
    #[test]
    fn reader_photo_menus_follow_the_viewer_permissions() {
        let mut photo =
            json!([{"id":7,"blobName":"reader.png","userId":6,"userName":"Sam","caption":"<bad>"}]);
        let menu = gallery(19, 3, false, &photo, &[]);
        assert_eq!(menu.matches("data-reason=").count(), 5);
        assert!(menu.contains("pins/19/photos/7") && !menu.contains("<bad>"));
        for viewer in [0, 6] {
            assert!(!gallery(19, viewer, false, &photo, &[]).contains("photo-flag"));
        }
        assert!(gallery(19, 6, false, &photo, &[]).contains("Delete photo"));
        photo[0]["flagged"] = json!(true);
        assert!(!gallery(19, 3, false, &photo, &[]).contains("photo-flag"));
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
        assert!(!gallery(4, 7, false, &photo, &[]).contains("hidden.jpg"));
    }
}

// Data is fetched only after the dashboard's in-transaction administrator check.
use super::*;

pub(super) const SOURCE: &str = include_str!("moderation.sql");

fn reason(name: &str, photo: bool) -> &str {
    match name {
        "wrong" => "Not this place or thing",
        "inappropriate" => "Inappropriate",
        "private" => "Person or private information",
        "spam" if photo => "Spam or advert",
        "spam" => "Spam",
        "harassment" => "Harassment or hate",
        "misleading" => "Misleading",
        "other" => "Something else",
        _ => name,
    }
}

pub(super) fn action(out: &mut String, url: &str, label: &str, question: &str, danger: bool) {
    let class = if danger { "danger" } else { "keep" };
    let _ = write!(
        out,
        r#"<button type="button" disabled class="{class}" data-admin-action="{}" data-confirm="{}">{label}</button>"#,
        esc(url),
        esc(question)
    );
}

fn report(out: &mut String, row: &Value) {
    let kind = field(row, "kind");
    let photo = kind == "photo";
    let Some(item) = row["item"].as_i64().filter(|&n| n > 0) else {
        return;
    };
    let hidden = row["hidden"] == true;
    let pin = row["pin"]
        .as_i64()
        .filter(|&n| n > 0 && n <= i64::from(i32::MAX));
    let author = row["author"].as_str().unwrap_or("Unknown");
    let text = field(row, "content");
    let _ = write!(
        out,
        r#"<li data-report="{kind}" data-review-row><div class="review-content"><div class="review-meta"><strong>{}</strong>"#,
        esc(author)
    );
    if let Some(pin) = pin {
        let title = field(row, "title");
        let _ = write!(
            out,
            r#" on <a href="{}">{}</a>"#,
            esc(&pin_path(pin as i32, title)),
            esc(title)
        );
    } else if kind == "message" {
        let recipients = items(row, "recipients")
            .iter()
            .map(|v| v.as_str().unwrap_or("Unknown"))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = write!(out, " to {}", esc(&recipients));
    }
    let _ = write!(out, " · <time>{}</time>", esc(field(row, "created")));
    if row["unsent"] == true {
        out.push_str(" · since unsent");
    }
    out.push_str("</div>");
    for (i, blob) in items(row, "images")
        .iter()
        .filter_map(Value::as_str)
        .enumerate()
    {
        // Reports contain storage keys. Do not load sender-controlled remote URLs.
        if blob.split('/').any(|part| matches!(part, "" | "." | "..")) || blob.contains([':', '\\'])
        {
            continue;
        }
        if let Some(url) = image_url(&json!({"thumbName":blob})) {
            let alt = if photo && !text.is_empty() {
                text.to_owned()
            } else {
                format!("Reported image {}", i + 1)
            };
            let _ = write!(
                out,
                r#"<a class="review-photo" href="{0}" target="_blank" rel="noopener noreferrer"><img src="{0}" alt="{1}" loading="lazy" width="96" height="96" referrerpolicy="no-referrer"></a>"#,
                esc(&url),
                esc(&alt)
            );
        }
    }
    if !text.is_empty() {
        let _ = write!(out, r#"<p dir="auto">{}</p>"#, esc(text));
    }
    let count = row["reports"].as_u64().unwrap_or_default();
    let noun = if photo { "flag" } else { "report" };
    let _ = write!(
        out,
        r#"<div class="review-reasons"><strong>{count} {noun}{}</strong>"#,
        if count == 1 { "" } else { "s" }
    );
    if hidden {
        out.push_str("<strong>Hidden</strong>");
    }
    let mut counts = BTreeMap::new();
    for name in items(row, "reasons").iter().filter_map(Value::as_str) {
        *counts.entry(name).or_insert(0_u64) += 1;
    }
    for (name, n) in counts {
        let _ = write!(out, "<span>{}", esc(reason(name, photo)));
        if n > 1 {
            let _ = write!(out, " ×{n}");
        }
        out.push_str("</span>");
    }
    out.push_str("</div>");
    for note in items(row, "notes").iter().filter_map(Value::as_str) {
        let _ = write!(
            out,
            r#"<p class="review-meta" dir="auto">“{}”</p>"#,
            esc(note)
        );
    }
    out.push_str(r#"</div><div class="review-actions">"#);
    let (label, question) = match (photo, hidden) {
        (true, true) => ("Restore", "Restore this photo and close all flags?"),
        (true, false) => ("Keep", "Keep this photo and close all flags?"),
        _ => ("Dismiss", "Dismiss all reports for this item?"),
    };
    action(
        out,
        &format!("/api/admin/{kind}-reports/{item}"),
        label,
        question,
        false,
    );
    if let Some(pin) = pin
        && matches!(kind, "photo" | "comment")
    {
        let part = if photo { "photos" } else { "comment" };
        action(
            out,
            &format!("/api/pins/{pin}/{part}/{item}"),
            "Remove",
            &format!("Remove this {kind} from pin #{pin}?"),
            true,
        );
    }
    out.push_str(r#"</div><span role="status"></span></li>"#);
}

pub(super) fn render(out: &mut String, values: &[Value]) {
    for (kind, title, intro, empty) in [
        (
            "comment",
            "Comments",
            "A comment is hidden from readers after 10 reports. Dismiss its reports to keep it or remove the comment.",
            "No reported comments.",
        ),
        (
            "message",
            "Messages",
            "Recipients reported these direct messages. Each entry shows only the message as it appeared when reported.",
            "No reported messages.",
        ),
        (
            "photo",
            "Photos",
            "A photo is hidden after 3 flags. Keep or restore it to close its flags, or remove it from the pin.",
            "No flagged photos.",
        ),
    ] {
        let _ = write!(
            out,
            r#"<section class="review-section"><h2>{title}</h2><p>{intro}</p><ul class="review-list">"#
        );
        for row in values.iter().filter(|row| field(row, "kind") == kind) {
            report(out, row);
        }
        let _ = write!(out, r#"</ul><p class="review-empty">{empty}</p></section>"#);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moderation_controls_and_escaped_content() {
        let mut html = String::new();
        render(
            &mut html,
            &[
                json!({"kind":"comment","item":11,"pin":5,"title":"A test","content":"<script>&","hidden":true,"reasons":["spam","spam","other"],"reports":3}),
                json!({"kind":"photo","item":12,"pin":6,"images":["users/photo.jpg","https://bad.invalid/x"],"notes":["<unsafe>"],"hidden":true,"content":"\" onload=\"bad"}),
                json!({"kind":"photo","item":13,"pin":6,"hidden":false}),
                json!({"kind":"message","item":14,"unsent":true,"recipients":["@viewer"],"content":"reported snapshot"}),
            ],
        );
        for text in [
            "/pin/5/a-test",
            "Spam ×2",
            "Hidden",
            "&lt;script&gt;",
            "&lt;unsafe&gt;",
            "users/photo.jpg",
            "/api/pins/5/comment/11",
            "/api/pins/6/photos/12",
            "/api/admin/photo-reports/13",
            ">Keep<",
            ">Restore<",
            "since unsent",
            "to @viewer",
            "reported snapshot",
            "/api/admin/message-reports/14",
        ] {
            assert!(html.contains(text), "{text}");
        }
        assert_eq!(html.matches("data-admin-action=").count(), 7);
        assert_eq!(html.matches(" disabled ").count(), 7);
        assert!(
            !html.contains("bad.invalid")
                && !html.contains("<script>")
                && !html.contains("onload=\"bad")
        );
        assert!(
            !SOURCE.contains("m.body")
                && !SOURCE.contains("m.images")
                && !SOURCE.contains("conversationId")
        );
    }
}

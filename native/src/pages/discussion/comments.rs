use super::*;
use std::collections::HashMap;

static COPY: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("comments.json")).expect("comment labels"));

// The comment API accepts replies to roots and first-level replies.
const MAX_DEPTH: u8 = 2;
const SMILE: &str = r#"<svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="10"/><path d="M8 14s1.5 2 4 2 4-2 4-2M9 9h.01M15 9h.01"/></svg>"#;
const REPLY: &str = r#"<svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 17-5-5 5-5M20 18v-2a4 4 0 0 0-4-4H4"/></svg>"#;

struct Thread {
    pin: i32,
    viewer: i32,
    admin: bool,
    login: String,
    lang: &'static str,
    copy: &'static Value,
}

impl Thread {
    fn text(&self, key: &str) -> String {
        esc(field(self.copy, key))
    }

    fn mood(&self, out: &mut String, rows: &[Value]) {
        // COMMENTS returns rows in creation order. Keep this calculation
        // independent of display order, which groups newer replies with parents.
        let visible = rows.iter().filter(|row| row["hidden"] != true);
        let total = visible.clone().count();
        let scores: Vec<_> = visible
            .filter_map(|row| row["sentiment"].as_f64())
            .filter(|score| (-1.0..=1.0).contains(score))
            .collect();
        let scored = scores.len();
        if scored == 0 {
            return;
        }
        let mean = |values: &[f64]| values.iter().sum::<f64>() / values.len() as f64;
        let average = mean(&scores);
        let (tone, label) = if average >= 0.25 {
            ("positive", "moodPositive")
        } else if average <= -0.25 {
            ("negative", "moodNegative")
        } else {
            ("mixed", "moodMixed")
        };
        let _ = write!(
            out,
            r#"<div class="comment-mood {tone}" aria-label="{}"><div><strong>{}</strong>"#,
            self.text("mood"),
            self.text(label)
        );
        if scored >= 4 {
            let recent = ((scored + 1) / 3).max(2);
            let (older, newer) = scores.split_at(scored - recent);
            let shift = mean(newer) - mean(older);
            let (trend, path) = if shift >= 0.2 {
                ("warming", "M3 17l6-6 4 4 8-8M15 7h6v6")
            } else if shift <= -0.2 {
                ("cooling", "M3 7l6 6 4-4 8 8M15 17h6v-6")
            } else {
                ("steady", "")
            };
            let _ = write!(out, r#"<span class="{trend}">"#);
            if !path.is_empty() {
                let _ = write!(
                    out,
                    r#"<svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="{path}"/></svg>"#
                );
            }
            let _ = write!(out, "{}</span>", self.text(trend));
        }
        let key = if scored == total {
            "fromAll"
        } else {
            "fromSome"
        };
        let count = updates::count(self.copy, key, total, self.lang)
            .replace("{scored}", &scored.to_string());
        let title = self
            .text("averageToneTitle")
            .replace("{value}", &format!("{average:.2}"));
        let _ = write!(
            out,
            r#"<small>{count}</small></div><div>{}<span role="meter" aria-valuemin="-1" aria-valuemax="1" aria-valuenow="{average:.2}" aria-label="{}" title="{title}"><i style="left:{:.2}%"></i></span>{}</div></div>"#,
            self.text("negative"),
            self.text("averageTone"),
            50.0 + 46.0 * average,
            self.text("positive")
        );
    }

    fn actions(&self, out: &mut String, row: &Value, reply: bool) {
        let visible = row["hidden"] != true;
        if self.viewer == 0 {
            if visible {
                let _ = write!(
                    out,
                    r#"<a class="comment-login" href="{}" aria-label="{1}" title="{1}">{SMILE}</a>"#,
                    self.login,
                    self.text("logInToReact")
                );
            }
            return;
        }
        let owner = row["userId"].as_i64().unwrap_or_default();
        let delete = self.admin || owner == i64::from(self.viewer);
        if !visible && !delete {
            return;
        }
        let can_block = owner > 0 && owner != i64::from(self.viewer);
        let n = id(row);
        let _ = write!(
            out,
            r#"<span class="comment-actions" data-comment-pin="{}" data-comment-id="{n}" data-author-id="{owner}" data-can-block="{can_block}" data-author-name="{}" data-can-delete="{delete}" data-reportable="{visible}" hidden>"#,
            self.pin,
            esc(field(row, "userName"))
        );
        if visible {
            let _ = write!(
                out,
                r#"<button type="button" class="comment-react" aria-label="{0}" title="{0}" aria-expanded="false" data-mine="{1}">{SMILE}</button>"#,
                self.text("chooseReaction"),
                esc(field(row, "myReaction"))
            );
            if reply {
                let _ = write!(
                    out,
                    r#"<button type="button" class="comment-reply" aria-label="{0}" title="{0}" aria-controls="reply-{n}" aria-expanded="false">{REPLY}</button>"#,
                    self.text("reply")
                );
            }
        }
        let _ = write!(
            out,
            r#"<button type="button" class="comment-menu" aria-label="{0}" title="{0}" aria-haspopup="menu" aria-expanded="false">{1}</button></span>"#,
            self.text("moreActions"),
            pin_card::dots()
        );
    }

    fn item(&self, out: &mut String, row: &Value, depth: u8) {
        let n = id(row);
        let pin = self.pin;
        let name = esc(field(row, "userName"));
        let visible = row["hidden"] != true;
        let reply = self.viewer > 0 && visible && depth < MAX_DEPTH;
        let _ = write!(
            out,
            r#"<article id="comment-{n}"><span class="comment-avatar" aria-hidden="true">"#
        );
        if let Some(src) = image_url(&json!({"thumbName":row["userPictureUrl"]})) {
            let _ = write!(
                out,
                r#"<img src="{}" alt="" loading="lazy" referrerpolicy="no-referrer">"#,
                esc(&src)
            );
        }
        let _ = write!(
            out,
            r#"</span><div><div class="comment-byline">{name}</div><div class="comment-row">"#
        );
        if visible {
            let _ = write!(
                out,
                r#"<div class="comment-bubble">{}<span class="comment-counts" data-counts="{}" aria-live="polite"></span></div>"#,
                esc(field(row, "text")),
                esc(&row["reactions"].to_string())
            );
        } else {
            let _ = write!(
                out,
                r#"<div class="comment-hidden">{}</div>"#,
                self.text("hiddenByReports")
            );
        }
        self.actions(out, row, reply);
        out.push_str("</div>");
        if reply {
            let _ = write!(
                out,
                r#"<form id="reply-{n}" hidden method="post" action="/api/pins/{pin}/comment" data-request="comment"><input type="hidden" name="parentCommentId" value="{n}"><textarea name="text" rows="2" required placeholder="{0}" aria-label="{0}"></textarea><div><button type="button" data-cancel-reply>{1}</button><button type="submit" disabled aria-label="Post reply">{2}</button></div><span role="status"></span></form>"#,
                self.text("replyPlaceholder"),
                esc(locale::label(self.lang, "Cancel")),
                self.text("reply")
            );
        }
        if self.viewer > 0 && (visible || self.admin || row["userId"] == self.viewer) {
            out.push_str(r#"<div class="comment-fallback">"#);
            out.push_str(&controls(
                &format!("/api/pins/{pin}/comment/{n}"),
                row,
                false,
                self.viewer,
                self.admin,
            ));
            out.push_str("</div>");
        }
        out.push_str("</div></article>");
    }

    fn list(&self, out: &mut String, children: &HashMap<i64, Vec<&Value>>, parent: i64, depth: u8) {
        let Some(rows) = children.get(&parent) else {
            return;
        };
        out.push_str("<ul>");
        for row in rows {
            out.push_str("<li>");
            self.item(out, row, depth);
            if depth < MAX_DEPTH {
                self.list(out, children, id(row), depth + 1);
            }
            out.push_str("</li>");
        }
        out.push_str("</ul>");
    }
}

pub(super) fn comments(pin: i32, viewer: i32, admin: bool, rows: &Value) -> String {
    let lang = locale::current().unwrap_or("en");
    let thread = Thread {
        pin,
        viewer,
        admin,
        login: esc(&signin::link("/login", &format!("/pin/{pin}#comments"))),
        lang,
        copy: COPY.get(lang).unwrap_or(&COPY["en"]),
    };
    let rows = rows.as_array().map(Vec::as_slice).unwrap_or_default();
    let mut html = format!(
        r#"<section id="comments" aria-labelledby="comments-heading"><h2 id="comments-heading">{}</h2>"#,
        thread.text("heading")
    );
    thread.mood(&mut html, rows);
    // The API omits deleted and blocked authors. Promote surviving children
    // to roots, as on the original page, so a missing parent loses no replies.
    let mut children: HashMap<i64, Vec<&Value>> = HashMap::new();
    let mut depth: HashMap<i64, u8> = HashMap::new();
    for row in rows {
        let parent = row["parentCommentId"]
            .as_i64()
            .filter(|p| depth.get(p).is_some_and(|d| *d < MAX_DEPTH))
            .unwrap_or_default();
        depth.insert(id(row), depth.get(&parent).map_or(0, |d| d + 1));
        children.entry(parent).or_default().push(row);
    }
    thread.list(&mut html, &children, 0, 0);
    if viewer > 0 {
        let _ = write!(
            html,
            r#"<form action="/api/pins/{pin}/comment" method="post" data-request="comment"><textarea required name="text" rows="3" placeholder="{0}" aria-label="{0}"></textarea><button type="submit" disabled>{1}</button><span role="status"></span></form>"#,
            thread.text("addPlaceholder"),
            thread.text("post")
        );
    } else {
        let key = if rows.is_empty() {
            "logInToPostFirst"
        } else {
            "logInToAdd"
        };
        let prompt = thread
            .text(key)
            .replace("&lt;login&gt;", &format!(r#"<a href="{}">"#, thread.login))
            .replace("&lt;/login&gt;", "</a>");
        let _ = write!(html, "<p>{prompt}</p>");
    }
    html.push_str("</section>");
    html
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guest_reaction_and_composer_return_to_the_pin() {
        let empty = comments(42, 0, false, &Value::Null);
        assert!(empty.contains(r#"<a href="/login?redirect=%2Fpin%2F42%23comments">Log in</a> to post the first comment on this pin"#), "{empty}");
        let page = comments(
            42,
            0,
            false,
            &json!([
                {"id":1,"text":"<b>words</b>","userName":"<bad>","userPictureUrl":"https://img.example/face.png","reactions":{"love":2}},
                {"id":2,"hidden":true,"text":"secret","reactions":{"angry":9}}
            ]),
        );
        assert!(page.contains("Log in</a> to add a comment"));
        assert_eq!(page.matches(r#"class="comment-login""#).count(), 1);
        assert_eq!(page.matches("%2Fpin%2F42%23comments").count(), 2);
        assert!(page.contains("https://img.example/face.png"));
        assert!(page.contains("Hidden after reports from readers."));
        assert!(page.contains("love") && !page.contains("angry"));
        assert!(!page.contains("<bad>") && !page.contains("<b>words") && !page.contains("secret"));
        assert!(!page.contains("<form") && !page.contains("comment-menu"));
    }

    #[test]
    fn replies_are_nested_to_api_depth_and_survive_a_missing_parent() {
        let page = comments(
            1,
            5,
            false,
            &json!([
                {"id":1,"text":"root","userId":5},
                {"id":2,"text":"orphan","parentCommentId":99,"userId":6},
                {"id":3,"text":"reply","parentCommentId":1,"userId":6},
                {"id":4,"text":"last","parentCommentId":3,"userId":7}
            ]),
        );
        assert!(page.contains(r#"</article><ul><li><article id="comment-3">"#));
        assert!(page.contains(r#"</article><ul><li><article id="comment-4">"#));
        assert!(page.contains(r#"</ul></li><li><article id="comment-2">"#));
        assert_eq!(page.matches(r#"class="comment-reply""#).count(), 3);
        assert!(page.contains(r#"name="parentCommentId" value="3""#));
        assert!(!page.contains(r#"name="parentCommentId" value="4""#));
        assert_eq!(page.matches(r#"data-can-delete="true""#).count(), 1);
        assert_eq!(page.matches(r#"data-can-block="true""#).count(), 3);
        assert!(page.find("orphan").unwrap() < page.find("Add a comment...").unwrap());
    }

    #[test]
    fn only_author_or_admin_can_remove_hidden_comments() {
        let rows = json!([{"id":1,"userId":7,"hidden":true,"text":"redacted"}]);
        for (viewer, admin, delete) in [
            (0, false, false),
            (5, false, false),
            (7, false, true),
            (5, true, true),
        ] {
            let page = comments(1, viewer, admin, &rows);
            assert_eq!(page.contains("Delete comment"), delete);
            assert_eq!(
                page.contains(r#"data-can-delete="true" data-reportable="false""#),
                delete
            );
            assert!(
                !page.contains("redacted")
                    && !page.contains("comment-react")
                    && !page.contains("comment-reply")
            );
        }
    }

    #[test]
    fn tone_excludes_hidden_and_unscored_rows_and_compares_by_time() {
        let mut rows = json!([{"id":1,"hidden":true,"sentiment":1},{"id":2}]);
        assert!(!comments(1, 0, false, &rows).contains("comment-mood"));
        for (index, sentiment) in [-0.5, -0.5, 1.0, 1.0].into_iter().enumerate() {
            rows.as_array_mut()
                .unwrap()
                .push(json!({"id":index+3,"sentiment":sentiment}));
        }
        let page = comments(1, 0, false, &rows);
        assert!(page.contains("Mostly positive") && page.contains("Warming up"));
        assert!(page.contains("from 4 of 5 comments") && page.contains(r#"aria-valuenow="0.25""#));
        assert!(page.contains("left:61.50%"));
        assert_eq!(COPY.as_object().unwrap().len(), 16);
        for labels in COPY.as_object().unwrap().values() {
            for key in ["logInToAdd", "logInToPostFirst"] {
                assert!(
                    field(labels, key).contains("<login>")
                        && field(labels, key).contains("</login>")
                );
            }
        }
    }
}

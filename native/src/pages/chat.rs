use super::*;
use crate::messages::{inbox_data, people_data, thread_data};

fn preview(m: &Value) -> String {
    if m["unsent"] == true {
        return "Message removed".into();
    }
    let body = field(m, "body");
    if body.is_empty() {
        "Photo attachment".into()
    } else {
        esc(body)
    }
}
pub(super) async fn page(
    State(app): State<App>,
    headers: HeaderMap,
    Query(q): Query<Params>,
) -> Result<Response> {
    let id = crate::auth::viewer(&app, &headers).await?;
    if id == 0 {
        return Ok(Redirect::temporary("/login").into_response());
    }
    let mut html = String::from(
        r#"<section class="prose chat"><a href="/profile">My profile</a><h1><a href="/messages">Messages</a></h1>"#,
    );
    if let Some(other) = q.get("with").and_then(|s| s.parse::<i32>().ok()) {
        let data = thread_data(&app, id, other, &q).await?;
        let name = esc(field(&data["with"], "userName"));
        html.push_str(&format!(
            r#"<h2>{name}</h2><a href="/messages?with={other}">Latest messages</a>"#
        ));
        if data["blocked"] == true {
            html.push_str("<p>This conversation is blocked.</p>");
        } else {
            let rows = data["messages"]
                .as_array()
                .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
            if data["hasMore"] == true
                && let Some(first) = rows.first()
            {
                html.push_str(&format!(
                    r#" · <a href="/messages?with={other}&amp;before={}">Earlier messages</a>"#,
                    first["id"]
                ));
            }
            html.push_str(&format!(r#"<div id="conversation" data-user="{other}">"#));
            for msg in rows {
                let mine = msg["senderId"] == id;
                let author = if mine { "You" } else { &name };
                html.push_str(&format!(
                    r#"<article><strong>{author}</strong> <time>{}</time>"#,
                    esc(field(msg, "utcCreatedDateTime"))
                ));
                if !msg["replyTo"].is_null() {
                    html.push_str(&format!(
                        "<blockquote>{}</blockquote>",
                        preview(&msg["replyTo"])
                    ));
                }
                html.push_str(&format!("<p>{}</p>", preview(msg)));
                if msg["unsent"] == false {
                    let action = if mine { "Unsend" } else { "Report" };
                    html.push_str(&format!(
                        r#"<button data-action="{action}" data-id="{}">{action}</button>"#,
                        msg["id"]
                    ));
                }
                html.push_str("</article>");
            }
            html.push_str(r#"<form method="post" id="compose"><label>New message<textarea rows="3" maxlength="4000" required></textarea></label><button>Send</button></form><output role="status"></output></div><script src="/assets/chat.js" defer></script>"#);
        }
    } else {
        html.push_str(r#"<form action="/messages"><label>Find a person<input type="search" required name="q" maxlength="80" placeholder="@handle"></label><button>Search</button></form>"#);
        if q.contains_key("q") {
            let people = people_data(&app, id, &q).await?;
            html.push_str("<h2>People</h2>");
            for p in people["people"].as_array().into_iter().flatten() {
                html.push_str(&format!(
                    r#"<p><a href="/messages?with={}">{}</a></p>"#,
                    p["id"],
                    esc(field(p, "userName"))
                ));
            }
            if people["people"] == json!([]) {
                html.push_str("<p>No matching people found.</p>");
            }
        }
        let data = inbox_data(&app, id, &q).await?;
        html.push_str(&format!("<h2>Inbox · {} unread</h2>", data["unreadCount"]));
        if data["conversations"] == json!([]) {
            html.push_str("<p>No messages yet.</p>");
        }
        for c in data["conversations"].as_array().into_iter().flatten() {
            let unread = if c["unread"] == true {
                " · Unread"
            } else {
                ""
            };
            html.push_str(&format!(
                r#"<article><a href="/messages?with={}">{}</a>{unread}<p>{}</p></article>"#,
                c["other"]["id"],
                esc(field(&c["other"], "userName")),
                preview(&c["lastMessage"])
            ));
        }
    }
    html.push_str("</section>");
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        doc("Messages", "", &html),
    )
        .into_response())
}
#[test]
fn private_content() {
    assert!(!preview(&json!({"body":"<script>"})).contains('<'));
    assert_eq!(
        preview(&json!({"body":"secret","unsent":true})),
        "Message removed"
    );
}

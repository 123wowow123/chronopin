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
fn attachments(msg: &Value) -> String {
    if msg["unsent"] == true {
        return String::new();
    }
    let mut out = String::new();
    for image in items(msg, "images")
        .iter()
        .filter_map(Value::as_str)
        .filter(|n| n.starts_with("message/") && !n.contains("..") && !n.contains('\\'))
        .take(10)
    {
        if let Some(src) = image_url(&json!({"thumbName":image})) {
            let src = esc(&src);
            let _ = write!(
                out,
                r#"<a href="{src}" rel="noreferrer" target="_blank"><img src="{src}" alt="Message attachment" loading="lazy"></a>"#
            );
        }
    }
    out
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
    let peer = q
        .get("with")
        .and_then(|n| n.parse::<i32>().ok())
        .filter(|n| *n > 0);
    let images = image_url(&json!({"thumbName":"message/"})).unwrap_or_default();
    // Keep the authorized view available until the interactive list or thread
    // can take over. Shared navigation assets never carry conversation data.
    let mut html = format!(
        r#"<section class="prose chat" data-messages-page data-viewer="{id}" data-user="{}" data-images="{}"><div data-chat-fallback><a href="/profile">My profile</a><h1><a href="/messages">Messages</a></h1>"#,
        peer.unwrap_or_default(),
        esc(&images)
    );
    if let Some(other) = peer {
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
            html.push_str(r#"<span id="chat-pagination">"#);
            if data["hasMore"] == true
                && let Some(first) = rows.first()
            {
                html.push_str(&format!(
                    r#" · <a href="/messages?with={other}&amp;before={}">Earlier messages</a>"#,
                    first["id"]
                ));
            }
            html.push_str(&format!(
                r#"</span><div id="conversation" data-user="{other}" data-images="{}"><div id="chat-list" aria-live="polite">"#,
                esc(&images)
            ));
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
                    html.push_str(&attachments(msg));
                    let _ = write!(
                        html,
                        r#"<button data-action="Reply" data-id="{}">Reply</button>"#,
                        msg["id"]
                    );
                    let action = if mine { "Unsend" } else { "Report" };
                    html.push_str(&format!(
                        r#"<button data-action="{action}" data-id="{}">{action}</button>"#,
                        msg["id"]
                    ));
                }
                if mine
                    && msg["unsent"] == false
                    && let (Some(mid), Some(read)) =
                        (msg["id"].as_i64(), data["otherLastReadMessageId"].as_i64())
                    && mid <= read
                {
                    html.push_str("<small> Read</small>");
                }
                html.push_str("</article>");
            }
            html.push_str(r#"</div><form method="post" id="compose"><div hidden id="reply-preview"><span></span><button type="button">Cancel reply</button></div><label>New message<textarea rows="3" maxlength="4000"></textarea></label><label>Attach up to 10 photos<input type="file" accept="image/*" multiple></label><button type="submit">Send</button></form><output role="status"></output></div>"#);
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
        html.push_str(&format!(
            r#"<div id="chat-inbox" aria-live="polite"><h2>Inbox · {} unread</h2>"#,
            data["unreadCount"]
        ));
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
        html.push_str(r#"</div>"#);
    }
    html.push_str("</div></section>");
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

#[test]
fn private_attachments() {
    let mut msg = json!({"images":["message/42-good.jpg","https://outside.invalid/tracking","message/../bad.jpg"]});
    let html = attachments(&msg);
    assert!(
        html.contains("42-good.jpg")
            && !html.contains("outside.invalid")
            && !html.contains("bad.jpg")
    );
    msg["unsent"] = true.into();
    assert!(attachments(&msg).is_empty());
}

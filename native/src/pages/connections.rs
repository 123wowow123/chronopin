use super::*;
use crate::{db_error, social};

const PRIVATE: [(header::HeaderName, &str); 1] = [(header::CACHE_CONTROL, "private, no-store")];

pub(super) async fn user(
    State(app): State<App>,
    headers: HeaderMap,
    Path(id): Path<i32>,
) -> Result<Response> {
    social::actor(&app, &headers, false).await?;
    let db = app.db().await?;
    let row = db
        .query_opt(
            r#"SELECT row_to_json(p) FROM (
        SELECT id,"userName","firstName","lastName","pictureUrl",about,"websiteUrl"
        FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL) p"#,
            &[&id],
        )
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?;
    Ok((PRIVATE, Json(row.get::<_, Value>(0))).into_response())
}

pub(super) async fn following(
    State(app): State<App>,
    headers: HeaderMap,
    Path(id): Path<i32>,
    Query(params): Query<Params>,
) -> Result<Response> {
    let viewer = social::actor(&app, &headers, false).await?;
    if viewer != id {
        return Ok((
            StatusCode::FORBIDDEN,
            PRIVATE,
            Json(json!({"message":"you can only view your own following list"})),
        )
            .into_response());
    }
    Ok((PRIVATE, Json(list(&app, viewer, &params).await?)).into_response())
}

fn filters(p: &Params) -> (&str, Option<i32>, usize) {
    let handle = p
        .get("q")
        .map(|v| v.trim().trim_start_matches('@'))
        .unwrap_or("");
    let after = p
        .get("after")
        .and_then(|v| v.parse::<i32>().ok())
        .filter(|n| *n > 0);
    let limit = p
        .get("limit")
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(20)
        .min(100);
    (handle, after, limit)
}

// Match literal substrings, including underscores and percent signs. Keep the
// count independent of the cursor, including when the last page is empty.
const LIST: &str = r#"WITH matches AS MATERIALIZED (
    SELECT f.id AS cursor,u.id,u."userName",u."pictureUrl"
    FROM "Follow" f JOIN "User" u ON u.id=f."followeeId"
    WHERE f."followerId"=$1 AND f."utcDeletedDateTime" IS NULL AND u."utcDeletedDateTime" IS NULL
    AND ($2::text='' OR strpos(lower(u."userName"::text),lower($2))>0)
), page AS (
    SELECT * FROM matches WHERE $3::int IS NULL OR cursor<$3 ORDER BY cursor DESC LIMIT $4
)
SELECT (SELECT count(*) FROM matches),coalesce(json_agg(page ORDER BY cursor DESC),'[]'::json) FROM page"#;

fn payload(total: i64, mut rows: Vec<Value>, limit: usize) -> Value {
    let next = if rows.len() > limit {
        rows[limit - 1]["cursor"].as_i64()
    } else {
        None
    };
    rows.truncate(limit);
    for row in &mut rows {
        if let Some(user) = row.as_object_mut() {
            user.remove("cursor");
        }
    }
    json!({"following":rows,"total":total,"next":next})
}

async fn list(app: &App, viewer: i32, p: &Params) -> Result<Value> {
    let (q, after, limit) = filters(p);
    let db = app.db().await?;
    let row = db
        .query_one(LIST, &[&viewer, &q, &after, &(limit as i64 + 1)])
        .await
        .map_err(db_error)?;
    let Value::Array(rows) = row.get::<_, Value>(1) else {
        return Err(StatusCode::INTERNAL_SERVER_ERROR);
    };
    Ok(payload(row.get(0), rows, limit))
}

const BLOCKS: &str = r#"SELECT b."blockedId",u."userName"::text,false,b."utcCreatedDateTime" FROM "UserBlock" b
    JOIN "User" u ON u.id=b."blockedId" AND u."utcDeletedDateTime" IS NULL WHERE b."blockerId"=$1
    UNION ALL SELECT c.id,c.name::text,true,b."utcCreatedDateTime" FROM "CompanyBlock" b
    JOIN "Company" c ON c.id=b."companyId" WHERE b."userId"=$1 ORDER BY 3,4 DESC,1 DESC"#;
const COMPANIES: &str = r#"SELECT c.id,c.name::text,true FROM "CompanyFollow" f
    JOIN "Company" c ON c.id=f."companyId"
    WHERE f."userId"=$1 AND f."utcDeletedDateTime" IS NULL ORDER BY f.id DESC"#;

fn controls(ident: i32, name: &str, company: bool, follows: bool, blocked: bool) -> String {
    let (kind, link) = if company {
        (
            "companies",
            format!("/company/{}", component(&topic_slug(name))),
        )
    } else {
        (
            "users",
            format!("/search?q={}", component(&format!("user:{name}"))),
        )
    };
    let base = format!("/api/{kind}/{ident}");
    let mut out = format!(
        r#"<div class="relation"><a href="{link}">{}</a>"#,
        esc(name)
    );
    if !blocked {
        if !company {
            out.push_str(&navigation::contact(i64::from(ident), name, "", true));
        }
        let (verb, label) = if follows {
            ("DELETE", "Unfollow")
        } else {
            ("POST", "Follow")
        };
        let _ = write!(
            out,
            r#"<button data-relation="{base}/follow" data-method="{verb}" aria-pressed="{follows}">{label}</button>"#
        );
    }
    let (verb, label) = if blocked {
        ("DELETE", "Unblock")
    } else {
        ("PUT", "Block")
    };
    let _ = write!(
        out,
        r#"<button data-relation="{base}/block" data-method="{verb}" aria-pressed="{blocked}">{label}</button><span role="status"></span></div>"#
    );
    out
}
pub(super) async fn page(
    State(app): State<App>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(params): Query<Params>,
) -> Result<Response> {
    let viewer = crate::auth::viewer(&app, &headers).await?;
    if viewer <= 0 {
        return Ok(Redirect::temporary("/login").into_response());
    }
    let blocked = uri.path() == "/profile/blocked";
    let title = if blocked {
        "Blocked accounts"
    } else {
        "Following"
    };
    let intro = if blocked {
        "People and companies you’ve blocked. Unblock them to see their pins again."
    } else {
        "People and companies you follow."
    };
    let nav = account::tabs(uri.path());
    let mut out = format!(
        r#"<section class="profile-page">{nav}<h1 class="profile-heading">{title}</h1><p class="profile-intro">{intro}</p><div class="profile-grid">"#
    );
    if !blocked {
        let result = list(&app, viewer, &params).await?;
        let (q, after, limit) = filters(&params);
        let _ = write!(
            out,
            r#"<div class="profile-panel"><form class="profile-filter" method="get"><label>Filter by username<input name="q" value="{}"></label><button>Search</button> <a href="/profile/following">Reset</a></form><h2>People ({})</h2>"#,
            esc(q),
            result["total"]
        );
        let users = items(&result, "following");
        for u in users {
            out.push_str(&controls(
                id(u) as i32,
                field(u, "userName"),
                false,
                true,
                false,
            ));
        }
        if users.is_empty() {
            out.push_str("<p>No matching accounts.</p>");
        }
        if after.is_some() {
            let _ = write!(
                out,
                r#"<a href="/profile/following?q={}&amp;limit={limit}">First page</a> "#,
                component(q)
            );
        }
        if let Some(n) = result["next"].as_i64() {
            let _ = write!(
                out,
                r#"<a rel="next" href="/profile/following?after={n}&amp;q={}&amp;limit={limit}">More people →</a>"#,
                component(q)
            );
        }
        out.push_str("</div>");
    }
    let db = app.db().await?;
    let rows = db
        .query(if blocked { BLOCKS } else { COMPANIES }, &[&viewer])
        .await
        .map_err(db_error)?;
    for company in [false, true] {
        if !company && !blocked {
            continue;
        }
        out.push_str(r#"<div class="profile-panel">"#);
        out.push_str(if company {
            "<h2>Companies</h2>"
        } else {
            "<h2>People</h2>"
        });
        let mut empty = true;
        for row in rows.iter().filter(|r| r.get::<_, bool>(2) == company) {
            empty = false;
            out.push_str(&controls(
                row.get(0),
                row.get::<_, Option<&str>>(1).unwrap_or("Unnamed account"),
                company,
                !blocked,
                blocked,
            ));
        }
        if empty {
            out.push_str(match (blocked, company) {
                (true, true) => "<p>No blocked companies.</p>",
                (true, false) => "<p>No blocked people.</p>",
                _ => "<p>You aren’t following any companies yet.</p>",
            });
        }
        out.push_str("</div>");
    }
    out.push_str("</div></section>");
    Ok((PRIVATE, doc(title, "", &out)).into_response())
}

#[derive(Default)]
struct Follow {
    followers: i32,
    following: i32,
    selected: bool,
    reciprocal: bool,
    blocked: bool,
}

fn author_card(user: &Value, viewer: i32, state: &Follow) -> String {
    let author = id(user);
    let name = field(user, "userName");
    if author <= 0 || name.is_empty() {
        return String::new();
    }
    let picture = field(user, "pictureUrl");
    let mut html = format!(
        r#"<div class="pin-author relation" data-author-id="{author}"><a class="pin-handle" href="{}"><span class="pin-avatar" data-name="{}" aria-hidden="true">"#,
        pin_card::search_url("user", name),
        esc(name)
    );
    if let Some(src) = image_url(&json!({"thumbName":picture})) {
        let _ = write!(
            html,
            r#"<img src="{}" alt="" loading="lazy" referrerpolicy="no-referrer">"#,
            esc(&src)
        );
    }
    let _ = write!(html, "</span>{}</a>", esc(name));
    if i64::from(viewer) != author && !state.blocked {
        let lang = locale::current().unwrap_or("en");
        let text = |key: &str| esc(locale::label(lang, key));
        let suffix = if state.followers == 1 {
            "follower"
        } else {
            "followers"
        };
        let _ = write!(
            html,
            r#"<div class="pin-social"><span data-follow-totals>{} {suffix} · {} following</span><div>{}"#,
            state.followers,
            state.following,
            navigation::contact(author, name, picture, viewer > 0)
        );
        if viewer > 0 {
            let idle = if state.reciprocal {
                "Follow back"
            } else {
                "Follow"
            };
            let (method, caption) = if state.selected {
                ("DELETE", "Following")
            } else {
                ("POST", idle)
            };
            let _ = write!(
                html,
                r#"<button type="button" class="pin-follow" data-relation="/api/users/{author}/follow" data-method="{method}" aria-pressed="{}" data-following="{}" data-unfollow="{}" data-idle="{}">{}</button>"#,
                state.selected,
                text("Following"),
                text("Unfollow"),
                text(idle),
                text(caption)
            );
        } else {
            let _ = write!(
                html,
                r#"<a class="pin-follow" href="/login" data-login data-follow-author="{author}">{}</a>"#,
                text("Follow")
            );
        }
        html.push_str(r#"</div></div><span role="status"></span>"#);
    }
    html.push_str("</div>");
    html
}

pub(super) async fn pin_controls(app: &App, viewer: i32, p: &Value) -> Result<String> {
    let user = &p["user"];
    let author = id(user) as i32;
    if author <= 0 || author == viewer || field(user, "userName").is_empty() {
        return Ok(author_card(user, viewer, &Follow::default()));
    }
    let db = app.db().await?;
    let sql = format!(
        r#"SELECT s.*, EXISTS(SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($1,$2),($2,$1))) FROM ({}) s"#,
        social::USER_FOLLOW_STATUS
    );
    let row = db
        .query_one(&sql, &[&author, &viewer])
        .await
        .map_err(db_error)?;
    let state = Follow {
        followers: row.get(0),
        selected: row.get(1),
        following: row.get(2),
        reciprocal: row.get(3),
        blocked: row.get(4),
    };
    Ok(author_card(user, viewer, &state))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pin_author_controls_respect_viewer_and_follow_states() {
        let user =
            json!({"id":42,"userName":"@<Bob>","pictureUrl":"https://example.invalid/picture.png"});
        let mut state = Follow {
            followers: 1,
            following: 12,
            reciprocal: true,
            ..Follow::default()
        };
        let guest = author_card(&user, 0, &state);
        assert!(
            guest.contains("1 follower · 12 following") && guest.contains("data-follow-author")
        );
        assert!(!guest.contains("data-relation") && !guest.contains("<Bob>"));
        let owner = author_card(&user, 42, &state);
        assert!(
            owner.contains("pin-handle")
                && owner.contains("picture.png")
                && !owner.contains("pin-social")
        );
        let reader = author_card(&user, 7, &state);
        assert!(reader.contains("Follow back</button>") && reader.contains("/messages?with=42"));
        assert!(!reader.contains("/block"));
        state.selected = true;
        let following = author_card(&user, 7, &state);
        assert!(
            following.contains("Following</button>")
                && following.contains(r#"data-method="DELETE""#)
        );
        state.blocked = true;
        assert!(!author_card(&user, 7, &state).contains("pin-social"));
        assert!(author_card(&Value::Null, 7, &state).is_empty());
    }

    #[test]
    fn handle_and_page_bounds() {
        let mut p = Params::from([
            ("q".into(), " @@a_b% ".into()),
            ("after".into(), "-1".into()),
            ("limit".into(), "101".into()),
        ]);
        assert_eq!(filters(&p), ("a_b%", None, 100));
        p.insert("limit".into(), "0".into());
        p.insert("after".into(), "7".into());
        assert_eq!(filters(&p), ("a_b%", Some(7), 20));
    }
    #[test]
    fn opaque_follow_cursor() {
        let rows = vec![json!({"id":20,"cursor":55}), json!({"id":4,"cursor":51})];
        assert_eq!(
            payload(6, rows.clone(), 1),
            json!({"following":[{"id":20}],"next":55,"total":6})
        );
        assert!(payload(6, rows, 2)["next"].is_null());
        assert_eq!(
            payload(6, vec![], 20),
            json!({"following":[],"total":6,"next":null})
        );
    }
    #[test]
    fn relation_actions() {
        let html = controls(21, "<script>", false, true, false);
        assert!(!html.contains("<script>"));
        assert!(html.contains("/api/users/21/follow"));
        assert!(html.contains("Unfollow"));
        let company = controls(5, "Acme", true, false, true);
        assert!(company.contains("/api/companies/5/block"));
        assert!(company.contains("Unblock"));
        assert!(!company.contains("/follow"));
    }
}

//! Confirmed groups are public. Suggestions, dismissed pairs and decisions
//! belong only to an author of the pair or an admin, as in /api/pins/:id/duplicates.
use super::*;

pub(super) const SQL: &str = r#"(WITH
  linked AS (SELECT unnest("pinDuplicateGroup"($1)) AS id),
  permitted AS (
    SELECT p.id,d.status,d.reason,d.score,d.verdict,d."verdictReasoning"
    FROM "PinDuplicate" d JOIN "Pin" a ON a.id=$1 AND a."utcDeletedDateTime" IS NULL
    JOIN "Pin" p ON p.id=CASE WHEN d."pinId"=$1 THEN d."otherPinId" ELSE d."pinId" END
    WHERE $2>0 AND (d."pinId"=$1 OR d."otherPinId"=$1)
      AND NOT EXISTS (SELECT 1 FROM "CompanyBlock" b WHERE b."userId"=$2 AND b."companyId"=a."companyId")
      AND NOT EXISTS (SELECT 1 FROM "UserBlock" b WHERE (b."blockerId",b."blockedId") IN (($2,a."userId"),(a."userId",$2)))
      AND ($2 IN (a."userId",p."userId") OR EXISTS (
          SELECT 1 FROM "User" WHERE id=$2 AND role='admin' AND "utcDeletedDateTime" IS NULL))
  ),
  candidates AS (SELECT id FROM linked UNION SELECT id FROM permitted)
  SELECT jsonb_agg(entry ORDER BY entry.linked DESC, entry."favoriteCount" DESC,
    entry."viewCount" DESC, entry."likeCount" DESC, entry.posted, entry.id)
  FROM (
    SELECT p.id,p.title,p."utcCreatedDateTime" AS posted,u."userName",pic."thumbName",
      coalesce(pic."favoriteCount",0) AS "favoriteCount",coalesce(pic."viewCount",0) AS "viewCount",
      coalesce(pic."likeCount",0) AS "likeCount", l.id IS NOT NULL AS linked,
      d.status,d.reason,d.score,d.verdict,d."verdictReasoning"
    FROM candidates c JOIN "Pin" p ON p.id=c.id AND p."utcDeletedDateTime" IS NULL
    LEFT JOIN linked l ON p.id=l.id
    LEFT JOIN permitted d ON p.id=d.id
    LEFT JOIN "User" u ON u.id=p."userId" AND u."utcDeletedDateTime" IS NULL
    LEFT JOIN LATERAL (
      SELECT b."favoriteCount",b."viewCount",b."likeCount",b."Media.thumbName" AS "thumbName"
      FROM "PinBaseCache" b WHERE b.id=p.id AND b."utcDeletedDateTime" IS NULL
      ORDER BY b."Media.weight" DESC NULLS LAST,b."Media.id" LIMIT 1
    ) pic ON true
    WHERE NOT EXISTS (SELECT 1 FROM "CompanyBlock" b WHERE b."userId"=$2 AND b."companyId"=p."companyId")
      AND NOT EXISTS (SELECT 1 FROM "UserBlock" b WHERE (b."blockerId",b."blockedId") IN (($2,p."userId"),(p."userId",$2)))
  ) entry)"#;

static COPY: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/pin_duplicates.json")).expect("duplicate labels")
});

fn link(pin: &Value) -> String {
    format!(
        r#"<a href="{}" dir="auto">{}</a>"#,
        esc(&href(pin)),
        esc(field(pin, "title"))
    )
}

fn row(out: &mut String, p: &Value, tz: Tz, copy: &Value, leader: bool) {
    let text = |key| esc(field(copy, key));
    let linked = p["linked"] == true;
    let _ = write!(
        out,
        r#"<li data-other="{}"><div class="duplicate-info">"#,
        id(p)
    );
    if let Some(src) = image_url(p) {
        let _ = write!(
            out,
            r#"<img loading="lazy" referrerpolicy="no-referrer" alt="" src="{}">"#,
            esc(&src)
        );
    }
    let _ = write!(out, "<div>{}<small>", link(p));
    if let Some(name) = p["userName"].as_str() {
        let _ = write!(out, "<bdi>{}</bdi>", esc(name));
    }
    if let Ok(date) = DateTime::parse_from_rfc3339(field(p, "posted")) {
        let _ = write!(
            out,
            r#"<time datetime="{}">{}</time>"#,
            date.to_rfc3339(),
            date.with_timezone(&tz).format("%b %-d, %Y")
        );
    }
    if linked {
        let lang = locale::current().unwrap_or("en");
        let number = |key: &str| p[key].as_u64().unwrap_or_default() as usize;
        let watching = updates::count(copy, "count", number("favoriteCount"), lang);
        let views = updates::count(copy, "views", number("viewCount"), lang);
        let _ = write!(out, "<span>{watching} · {views}</span>");
        if leader {
            let _ = write!(out, "<strong>{}</strong>", text("onTimeline"));
        }
    } else {
        let note = if p["reason"] == "sourceUrl" {
            text("sameSource")
        } else {
            let percent = (p["score"].as_f64().unwrap_or_default() * 100.).round();
            text("titleSimilar").replace("{percent}", &percent.to_string())
        };
        let _ = write!(out, "<span>{note}</span>");
        let verdict = match field(p, "verdict") {
            "same" => Some("aiSame"),
            "different" => Some("aiDifferent"),
            "unsure" => Some("aiUnsure"),
            _ => None,
        };
        if let Some(label) = verdict {
            let _ = write!(out, r#"<strong class="{label}">{}</strong>"#, text(label));
        }
    }
    out.push_str("</small></div></div>");
    if !linked && p["verdict"].is_string() && p["verdictReasoning"].is_string() {
        let _ = write!(
            out,
            r#"<p dir="auto">{}</p>"#,
            esc(field(p, "verdictReasoning"))
        );
    }
    let mut button = |status: &str, key| {
        let _ = write!(
            out,
            r#"<button hidden type="button" data-decision="{status}">{}</button>"#,
            text(key)
        );
    };
    match (linked, field(p, "status")) {
        (true, "confirmed") => button("rejected", "unlink"),
        (false, "suggested") => {
            button("confirmed", "same");
            button("rejected", "notSame");
        }
        (false, "rejected") => button("confirmed", "sameAfterAll"),
        _ => {}
    }
    out.push_str("</li>");
}

pub(super) fn render(out: &mut String, data: &Value, pin: i32, tz: Tz) {
    let Some(rows) = data.as_array() else { return };
    let mut public = Vec::new();
    let mut suggested = Vec::new();
    let mut dismissed = Vec::new();
    for p in rows {
        if p["id"] == pin || id(p) <= 0 {
            continue;
        }
        if p["linked"] == true {
            public.push(p)
        } else if p["status"] == "suggested" {
            suggested.push(p)
        } else if p["status"] == "rejected" {
            dismissed.push(p)
        }
    }
    if public.is_empty() && suggested.is_empty() && dismissed.is_empty() {
        return;
    }
    let lang = locale::current().unwrap_or("en");
    let copy = &COPY[lang];
    let text = |key| esc(field(copy, key));
    let title = if !public.is_empty() {
        "alsoPinned"
    } else if !suggested.is_empty() {
        "possible"
    } else {
        "dismissed"
    };
    let _ = write!(
        out,
        r#"<section id="duplicates" aria-label="{}" data-duplicates="{pin}" data-save-failed="{}">"#,
        text(title),
        text("saveFailed")
    );
    if let Some(first) = rows.iter().find(|p| p["linked"] == true)
        && !public.is_empty()
    {
        let count = updates::count(copy, "sameEventPinned", public.len(), lang);
        let stack = if first["id"] == pin {
            text("stackThisOne")
        } else {
            text("stack").replace("{pin}", &link(first))
        };
        let _ = write!(
            out,
            "<h2>{}</h2><p>{count} {stack}</p><ul>",
            text("alsoPinned")
        );
        for p in public {
            row(out, p, tz, copy, id(first) == id(p));
        }
        out.push_str("</ul>");
    }
    if !suggested.is_empty() || !dismissed.is_empty() {
        out.push_str(r#"<div class="duplicate-review">"#);
        if !suggested.is_empty() {
            let _ = write!(
                out,
                r#"<details><summary class="duplicate-suggestions"><svg aria-hidden="true" viewBox="0 0 24 24"><path d="M12 2 4 5v6c0 5 3 8 8 11 5-3 8-6 8-11V5Z"/></svg>{}<span>{}</span></summary><p>{}</p><ul>"#,
                text("possible"),
                suggested.len(),
                text("privateNote")
            );
            for p in &suggested {
                row(out, p, tz, copy, false);
            }
            out.push_str("</ul>");
        }
        if !dismissed.is_empty() {
            let _ = write!(
                out,
                "<details><summary>{}</summary><ul>",
                text("dismissedCount").replace("{count}", &dismissed.len().to_string())
            );
            for p in dismissed {
                row(out, p, tz, copy, false);
            }
            out.push_str("</ul></details>");
        }
        if !suggested.is_empty() {
            out.push_str("</details>");
        }
        out.push_str("</div>");
    }
    out.push_str(r#"<p role="alert" hidden></p></section>"#);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn html(data: Value) -> String {
        let mut out = String::new();
        render(&mut out, &data, 1, chrono_tz::UTC);
        out
    }
    #[test]
    fn public_group_excludes_self_and_private_decisions() {
        assert!(html(json!([{"id":1,"linked":true}])).is_empty());
        let out = html(
            json!([{"id":7,"linked":true,"title":"A <test>"},{"id":1,"linked":true,"title":"Self"}]),
        );
        assert!(out.contains("A &lt;test&gt;") && out.contains("Shown on top"));
        assert!(!out.contains("Self") && !out.contains("data-decision"));
    }
    #[test]
    fn only_direct_pairs_have_actions_and_suggestions_start_closed() {
        let out = html(
            json!([{"id":1,"linked":true},{"id":2,"linked":true,"status":"confirmed"},{"id":3,"status":"suggested","score":0.83,"verdict":"different","verdictReasoning":"<script>"},{"id":4,"status":"rejected"}]),
        );
        assert!(out.contains("Unlink") && out.contains("83%") && out.contains("&lt;script&gt;"));
        assert_eq!(out.matches("data-decision=").count(), 4);
        assert_eq!(out.matches("<details>").count(), 2);
        assert!(out.contains(r#"class="duplicate-suggestions""#));
        assert!(!out.contains("<details open"));
    }
}

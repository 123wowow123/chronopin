use super::*;
use crate::db_error;
use std::sync::LazyLock;
static FIELDS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../listings/fields.json")).expect("listing fields")
});
pub(super) const MENU: &str = r#"<h2>New listing</h2><nav><a href="/listings?new=item">Item</a><a href="/listings?new=vehicle">Vehicle</a><a href="/listings?new=home">Home</a><a href="/listings?new=job">Job</a></nav>"#;
fn label(s: &str) -> String {
    let mut title = String::new();
    for ch in s.chars() {
        if title.is_empty() {
            title.extend(ch.to_uppercase());
        } else if ch.is_uppercase() {
            title.push(' ');
            title.push(ch.to_ascii_lowercase());
        } else {
            title.push(ch);
        }
    }
    title
}
fn scalar(v: &Value) -> String {
    match v {
        Value::String(s) => esc(s),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}
fn details(rule: &Value, v: &Value) -> String {
    let key = field(rule, "name");
    let title = label(key);
    let required = if rule["required"] == true {
        " required"
    } else {
        ""
    };
    let value = scalar(v);
    let attr = format!(r#"data-detail="{key}"{required}"#);
    let control = match field(rule, "type") {
        "select" | "multi" => {
            let multi = rule["type"] == "multi";
            let mut html = if multi {
                format!("<select multiple {attr}>")
            } else {
                format!(r#"<select {attr}><option value="">Choose…</option>"#)
            };
            for item in items(rule, "options") {
                let Some(option) = item.as_str() else {
                    continue;
                };
                let selected = if item == v || v.as_array().is_some_and(|a| a.contains(item)) {
                    " selected"
                } else {
                    ""
                };
                let _ = write!(
                    html,
                    r#"<option value="{}"{selected}>{}</option>"#,
                    esc(option),
                    esc(&label(option))
                );
            }
            html.push_str("</select>");
            html
        }
        "number" => format!(
            r#"<input type="number" {attr} min="{}" max="{}" step="{}" value="{value}">"#,
            rule["min"],
            rule["max"]
                .as_i64()
                .unwrap_or_else(|| i64::from(chrono::Datelike::year(&Utc::now())) + 1),
            rule["step"].as_f64().unwrap_or(1.)
        ),
        "bool" => format!(
            r#"<input type="checkbox" {attr}{}>"#,
            if v == true { " checked" } else { "" }
        ),
        _ => format!(
            r#"<input {attr} maxlength="{}" value="{value}">"#,
            rule["max"]
        ),
    };
    format!("<label>{title}{control}</label>")
}
fn form(kind: &str, v: &Value) -> Result<String> {
    let fields = FIELDS[kind].as_array().ok_or(BAD)?;
    let n = id(v);
    let (action, method, heading) = if n > 0 {
        (format!("/api/listings/{n}"), "PUT", "Edit listing")
    } else {
        ("/api/listings".to_owned(), "POST", "Create listing")
    };
    let mut out = format!(
        r#"<section class="prose account"><a href="/listings">My listings</a><h1>{heading} · {kind}</h1>
        <form method="post" action="{action}" data-request="listing" data-method="{method}">
        <input type="hidden" name="kind" value="{kind}">"#
    );
    if matches!(kind, "job" | "item") {
        let _ = write!(
            out,
            r#"<label>Title<input name="title" required maxlength="150" value="{}"></label>"#,
            scalar(&v["title"])
        );
    }
    let _ = write!(
        out,
        r#"<label>{} (USD)<input type="number" name="price" min="0" max="1000000000" step="0.01" required value="{}"></label>"#,
        if kind == "job" { "Pay" } else { "Price" },
        scalar(&v["price"])
    );
    for rule in fields {
        out.push_str(&details(rule, &v["details"][field(rule, "name")]));
    }
    let _ = write!(
        out,
        r#"<label>Description<textarea name="description" rows="6" maxlength="5000"{}>{}</textarea></label>
        <label>Location name<input name="name" maxlength="200" value="{}"></label>
        <label>Latitude<input name="latitude" type="number" min="-90" max="90" step="any" required value="{}"></label>
        <label>Longitude<input name="longitude" type="number" min="-180" max="180" step="any" required value="{}"></label>
        <button type="button" data-locate>Use current location</button>"#,
        if kind == "job" { " required" } else { "" },
        scalar(&v["description"]),
        scalar(&v["locationName"]),
        scalar(&v["locationLatitude"]),
        scalar(&v["locationLongitude"])
    );
    for (i, pic) in items(v, "photos").iter().enumerate() {
        let _ = write!(
            out,
            r#"<label><input type="checkbox" checked data-photo="{}"> Keep photo {}</label>"#,
            scalar(pic),
            i + 1
        );
    }
    if let Some(video) = v["video"].as_str() {
        let _ = write!(
            out,
            r#"<label><input type="checkbox" checked data-video="{}"> Keep video</label>"#,
            esc(video)
        );
    }
    let accept = if kind == "job" {
        "image/*"
    } else {
        "image/*,video/mp4,video/webm,video/quicktime"
    };
    let _ = write!(
        out,
        r#"<label>Upload media<input data-files type="file" multiple accept="{accept}"></label><small>Photos up to 15 MB. {}</small>
        <button disabled>{heading}</button><p role="status"></p></form><script defer src="/assets/forms.js"></script></section>"#,
        if kind == "job" {
            "One optional cover photo."
        } else {
            "One video up to 100 MB. Include at least one photo or video."
        }
    );
    Ok(out)
}
pub(super) async fn editor(app: &App, user: i32, p: &Params) -> Result<Response> {
    let db = app.pool.get().await.map_err(db_error)?;
    let html = if let Some(edit) = p.get("edit") {
        let n = edit.parse::<i32>().map_err(|_| BAD)?;
        let row=db.query_opt(r#"SELECT row_to_json(l) FROM (SELECT id,title,kind,price,description,details,photos,video,"locationName","locationLatitude","locationLongitude"
         FROM "Listing" WHERE id=$1 AND "userId"=$2 AND "utcDeletedDateTime" IS NULL) l"#,&[&n,&user]).await.map_err(db_error)?.ok_or(MISSING)?;
        let v: Value = row.get(0);
        form(field(&v, "kind"), &v)?
    } else {
        let row=db.query_one(r#"SELECT row_to_json(u) FROM (SELECT "locationName","locationLatitude","locationLongitude" FROM "User" WHERE id=$1) u"#,&[&user]).await.map_err(db_error)?;
        form(
            p.get("new").map(String::as_str).ok_or(BAD)?,
            &row.get::<_, Value>(0),
        )?
    };
    Ok(doc("Marketplace", "", &html).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_listing_kinds_use_server_rules() {
        for kind in ["home", "item", "job", "vehicle"] {
            let html = form(kind, &Value::Null).unwrap();
            for rule in items(&FIELDS, kind) {
                assert!(html.contains(&format!("data-detail=\"{}\"", field(rule, "name"))));
            }
            assert!(html.contains("name=\"latitude\""));
        }
        assert_eq!(form("arbitrary", &Value::Null), Err(BAD));
    }
    #[test]
    fn edit_preserves_attachments() {
        let html = form(
            "item",
            &json!({"id":2,"photos":["listing/1-photo.jpg"],"details":{"condition":"good"}}),
        )
        .unwrap();
        assert!(html.contains("listing/1-photo.jpg"));
        assert!(html.contains("value=\"good\" selected"));
        assert!(html.contains("/api/listings/2"));
    }
}

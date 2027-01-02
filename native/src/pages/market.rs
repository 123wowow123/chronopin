use super::*;
use crate::db_error;
use std::sync::LazyLock;
static FIELDS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../listings/fields.json")).expect("listing fields")
});
const TYPES: [(&str, &str, &str, &str); 4] = [
    (
        "item",
        "Item for sale",
        "One thing for sale, like a phone, a sofa or a bike.",
        "M3 3h9l9 9-9 9-9-9zM7 7h.01",
    ),
    (
        "vehicle",
        "Vehicle for sale",
        "A car, truck, motorcycle, boat or other vehicle.",
        "M3 17v-6l2-6h14l2 6v6H3zM3 11h18M6 14h2m8 0h2M5 17v3m14-3v3",
    ),
    (
        "home",
        "Home for sale or rent",
        "A house, apartment or room for sale or rent.",
        "M2 11 12 3l10 8M5 9v12h5v-7h4v7h5V9",
    ),
    (
        "job",
        "Job opening",
        "An opening at your business.",
        "M3 7h18v13H3zM9 7V4h6v3M3 12l9 2 9-2M12 13v3",
    ),
];

fn icon(path: &str) -> String {
    format!(
        r#"<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="{path}"/></svg>"#
    )
}

pub(super) fn tabs(listing: bool) -> String {
    let mut out = String::from(r#"<nav class="create-tabs" aria-label="What to create">"#);
    for (url, text, mark, on) in [
        (
            "/create",
            "Pin",
            "M12 21s-7-7-7-12a7 7 0 1 1 14 0c0 5-7 12-7 12ZM10 9a2 2 0 1 0 4 0 2 2 0 1 0-4 0",
            !listing,
        ),
        (
            "/create?type=listing",
            "Marketplace listing",
            "M2 4h3l3 12h11l3-9H6M9 20h.01M18 20h.01",
            listing,
        ),
    ] {
        let selected = if on { r#" aria-current="page""# } else { "" };
        let _ = write!(out, r#"<a href="{url}"{selected}>{}{text}</a>"#, icon(mark));
    }
    out.push_str("</nav>");
    out
}

pub(super) fn picker(create: bool) -> String {
    let mut out = if create {
        format!(
            r#"<section class="listing-picker"><div><h1>Create listing</h1>{}</div><p>Sell something on Marketplace without a pin. Choose what you’re listing, then add photos, a price and a location.</p>"#,
            tabs(true)
        )
    } else {
        String::from(
            r#"<section class="listing-picker"><h2>Create your first listing</h2><p>Choose a listing type or open a product’s pin and select “Sell this item here”.</p>"#,
        )
    };
    if create {
        out.push_str("<h2>Choose listing type</h2>");
    }
    out.push_str(r#"<ul class="listing-kinds">"#);
    let base = if create {
        "/create?type=listing&amp;kind="
    } else {
        "/listings?new="
    };
    for (kind, name, hint, path) in TYPES {
        let _ = write!(
            out,
            r#"<li><a href="{base}{kind}"><span>{}</span><span><strong>{name}</strong><small>{hint}</small></span></a></li>"#,
            icon(path)
        );
    }
    out.push_str("</ul>");
    if create {
        out.push_str(r#"<a href="/listings">My listings</a>"#);
    }
    out.push_str("</section>");
    out
}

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
fn caption(key: &str, option: &str) -> String {
    let name = match (key, option) {
        ("category", "moviesMusic") => "Movies & music",
        ("category", "bags") => "Bags & luggage",
        ("category", "womensClothing") => "Women’s clothing & shoes",
        ("category", "mensClothing") => "Men’s clothing & shoes",
        ("category", "jewelry") => "Jewelry & accessories",
        ("category", "health") => "Health & beauty",
        ("category", "pets") => "Pet supplies",
        ("category", "baby") => "Baby & kids",
        ("category", "toys") => "Toys & games",
        ("category", "electronics") => "Electronics & computers",
        ("category", "phones") => "Mobile phones",
        ("category", "crafts") => "Arts & crafts",
        ("category", "sports") => "Sports & outdoors",
        ("category", "instruments") => "Musical instruments",
        ("category", "antiques") => "Antiques & collectibles",
        ("category", "misc") => "Miscellaneous",
        ("condition", "likeNew") => "Used – like new",
        ("condition", "good") => "Used – good",
        ("condition", "fair") => "Used – fair",
        ("vin", "") => "VIN",
        ("vehicleType", "car") => "Car/truck",
        ("vehicleType", "rv") => "RV/camper",
        ("vehicleType", "commercial") => "Commercial/industrial",
        ("bodyStyle", "suv") => "SUV",
        ("bodyStyle", "small") => "Small car",
        ("fuelType", "pluginHybrid") => "Plug-in hybrid",
        ("transmission", "automatic") => "Automatic transmission",
        ("transmission", "manual") => "Manual transmission",
        ("cleanTitle", "") => "This vehicle has a clean title",
        ("offer", "") => "Home for sale or rent",
        ("propertyType", "room") => "Room only",
        ("bedrooms", "") => "Number of bedrooms",
        ("bathrooms", "") => "Number of bathrooms",
        ("squareFeet", "") => "Property square feet",
        ("laundry", "") => "Laundry type",
        ("laundry", "inUnit") => "In-unit laundry",
        ("laundry", "inBuilding") => "Laundry in building",
        ("laundry", "available") => "Laundry available",
        ("parking", "") => "Parking type",
        ("parking", "garage") => "Garage parking",
        ("parking", "street") => "Street parking",
        ("parking", "offStreet") => "Off-street parking",
        ("parking", "available") => "Parking available",
        ("airConditioning", "") => "Air conditioning type",
        ("airConditioning", "central") => "Central AC",
        ("airConditioning", "available") => "AC available",
        ("heating", "") => "Heating type",
        ("heating", "central") => "Central heating",
        ("heating", "electric") => "Electric heating",
        ("heating", "gas") => "Gas heating",
        ("heating", "radiator") => "Radiator heating",
        ("heating", "available") => "Heating available",
        ("jobCategory", "admin") => "Administrative",
        ("jobCategory", "beauty") => "Beauty & wellness",
        ("jobCategory", "food") => "Food & restaurant",
        ("jobCategory", "it") => "IT & software",
        ("jobCategory", "maintenance") => "Maintenance & repair",
        ("jobType", "fullTime") => "Full-time",
        ("jobType", "partTime") => "Part-time",
        ("maxPay", "") => "Maximum pay",
        ("locationType", "onSite") => "On-site",
        ("benefits", "retirement") => "401K",
        _ => return label(if option.is_empty() { key } else { option }),
    };
    esc(name)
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
    let title = caption(key, "");
    let required = if rule["required"] == true {
        " required"
    } else {
        ""
    };
    let value = scalar(v);
    let attr = format!(r#"data-detail="{key}" aria-label="{title}"{required}"#);
    let control = match field(rule, "type") {
        "select" | "multi" => {
            let multi = rule["type"] == "multi";
            let mut html = if multi {
                format!("<select multiple {attr}>")
            } else {
                format!(r#"<select {attr}><option value="">{title}</option>"#)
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
                    caption(key, option)
                );
            }
            html.push_str("</select>");
            html
        }
        "number" => format!(
            r#"<input type="number" placeholder="{title}" {attr} min="{}" max="{}" step="{}" value="{value}">"#,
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
            r#"<input {attr} placeholder="{title}" maxlength="{}" value="{value}">"#,
            rule["max"]
        ),
    };
    if rule["type"] == "bool" {
        return format!(
            r#"<label class="listing-check">{control}<span>{title}<small>No significant damage or salvage history.</small></span></label>"#
        );
    }
    let hint = if key == "vin" {
        "<small>Optional · Add your VIN so buyers can look up the vehicle’s history.</small>"
    } else if required.is_empty() && rule["type"] != "multi" {
        "<small>Optional</small>"
    } else {
        ""
    };
    format!(r#"<div class="listing-field">{control}{hint}</div>"#)
}
fn location(v: &Value, kind: &str) -> String {
    let label = if kind == "home" {
        "Rental or sale area"
    } else {
        "Location"
    };
    place_picker(v, label, "listing-places", true)
}

pub(super) fn place_picker(v: &Value, label: &str, list: &str, required: bool) -> String {
    let name = scalar(&v["locationName"]);
    let requirement = if required { " required" } else { "" };
    let pin =
        icon("M12 21s-7-7-7-12a7 7 0 1 1 14 0c0 5-7 12-7 12ZM10 9a2 2 0 1 0 4 0 2 2 0 1 0-4 0");
    let target = icon(
        "M4 12a8 8 0 1 0 16 0 8 8 0 1 0-16 0M10 12a2 2 0 1 0 4 0 2 2 0 1 0-4 0M12 2v4M12 18v4M2 12h4M18 12h4",
    );
    format!(
        r#"<div data-listing-place>
        <div class="listing-place-field">{pin}
        <input role="combobox" type="text" aria-autocomplete="list" aria-expanded="false" aria-controls="{list}" enterkeyhint="search" autocomplete="off" placeholder="{label}" aria-label="{label}" maxlength="200" value="{name}">
        <button type="button" data-listing-locate aria-label="Use current location" title="Use current location">{target}</button>
        <ul id="{list}" role="listbox" aria-label="{label}" hidden></ul></div>
        <small role="alert" hidden></small>
        <details data-location-manual><summary>Enter coordinates manually</summary>
        <label>Location name<input name="name" maxlength="200" value="{name}"></label>
        <div class="listing-pair"><label>Latitude<input name="latitude" type="number" min="-90" max="90" step="any"{requirement} value="{}"></label>
        <label>Longitude<input name="longitude" type="number" min="-180" max="180" step="any"{requirement} value="{}"></label></div>
        </details></div>"#,
        scalar(&v["locationLatitude"]),
        scalar(&v["locationLongitude"])
    )
}

fn media(kind: &str, v: &Value) -> String {
    let mut out = String::from(r#"<div class="listing-media">"#);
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
    let plus = icon("M12 5v14M5 12h14");
    let video = icon("m6 4 13 8-13 8z");
    let (max, button) = match kind {
        "job" => (1, "Add cover photo"),
        "vehicle" => (20, "Add photos"),
        "home" => (50, "Add photos"),
        _ => (10, "Add photos"),
    };
    let _ = write!(
        out,
        r#"<small data-photo-limit="{max}">Photos · Up to {max}</small><div class="listing-uploads"><label><span>{plus}</span>{button}<small>or drag and drop</small><input data-files type="file" multiple accept="image/*"></label>"#
    );
    if kind != "job" {
        let _ = write!(
            out,
            r#"<label><span>{video}</span>Add video<small>or drag and drop</small><input data-listing-video type="file" accept="video/mp4,video/webm,video/quicktime"></label>"#
        );
    }
    out.push_str("</div><small data-file-info>");
    out.push_str(if kind == "job" {
        "One optional cover photo up to 15 MB."
    } else {
        "Photos up to 15 MB each. One video up to 100 MB."
    });
    out.push_str("</small></div>");
    out
}

fn form(kind: &str, v: &Value) -> Result<String> {
    render_form(kind, v, false)
}

fn render_form(kind: &str, v: &Value, create: bool) -> Result<String> {
    let fields = FIELDS[kind].as_array().ok_or(BAD)?;
    let (_, title, _, _) = TYPES.iter().find(|t| t.0 == kind).ok_or(BAD)?;
    let n = id(v);
    let (action, method, heading, submit) = if n > 0 {
        (
            format!("/api/listings/{n}"),
            "PUT",
            format!("Edit {title}"),
            "Save changes",
        )
    } else {
        (
            "/api/listings".to_string(),
            "POST",
            title.to_string(),
            "Publish",
        )
    };
    let back = if create {
        "/create?type=listing"
    } else {
        "/listings"
    };
    let arrow = icon("M20 12H4m7-7-7 7 7 7");
    let mut out = format!(
        r#"<section class="listing-editor"><a class="listing-back" href="{back}" data-listing-back>{arrow}Back</a>
        <div class="listing-workspace"><form method="post" action="{action}" data-request="listing" data-method="{method}" data-create="{create}">
        <div class="listing-fields"><input type="hidden" name="kind" value="{kind}">
        <div><small>Marketplace</small><h1>{heading}</h1></div>"#
    );
    let order: &[&str] = match kind {
        "item" => &[
            "photos",
            "title",
            "price",
            "category",
            "condition",
            "description",
            "extras",
            "location",
        ],
        "vehicle" => &[
            "vin",
            "vehicleType",
            "photos",
            "vehicle",
            "location",
            "year",
            "make",
            "model",
            "mileage",
            "price",
            "bodyStyle",
            "exteriorColor",
            "interiorColor",
            "cleanTitle",
            "vehicleCondition",
            "fuelType",
            "transmission",
            "description",
        ],
        "home" => &[
            "photos",
            "offer",
            "propertyType",
            "bedrooms",
            "bathrooms",
            "price",
            "location",
            "description",
            "advanced",
            "squareFeet",
            "laundry",
            "parking",
            "airConditioning",
            "heating",
        ],
        "job" => &[
            "title",
            "description",
            "jobCategory",
            "jobType",
            "payType",
            "pay",
            "location",
            "locationType",
            "photos",
            "benefits",
        ],
        _ => return Err(BAD),
    };
    let detail = |key: &str| -> Result<String> {
        let rule = fields.iter().find(|rule| rule["name"] == key).ok_or(BAD)?;
        Ok(details(rule, &v["details"][key]))
    };
    for &key in order {
        match key {
            "photos" => out.push_str(&media(kind, v)),
            "location" => out.push_str(&location(v, kind)),
            "title" => {
                let text = if kind == "job" { "Job title" } else { "Title" };
                let _ = write!(
                    out,
                    r#"<input name="title" placeholder="{text}" aria-label="{text}" required maxlength="150" value="{}">"#,
                    scalar(&v["title"])
                );
            }
            "description" => {
                let (text, required) = if kind == "job" {
                    ("Job description", " required")
                } else {
                    ("Description", "")
                };
                let _ = write!(
                    out,
                    r#"<textarea name="description" placeholder="{text}" aria-label="{text}" rows="5" maxlength="5000"{required}>{}</textarea>"#,
                    scalar(&v["description"])
                );
            }
            "price" | "pay" => {
                let text = if key == "pay" {
                    "Minimum pay (USD)"
                } else {
                    "Price (USD)"
                };
                let price = format!(
                    r#"<input type="number" name="price" aria-label="{text}" placeholder="{text}" min="0" max="1000000000" step="0.01" required value="{}">"#,
                    scalar(&v["price"])
                );
                if key == "pay" {
                    let _ = write!(
                        out,
                        r#"<div class="listing-pair">{price}{}</div>"#,
                        detail("maxPay")?
                    );
                } else {
                    out.push_str(&price);
                }
            }
            "vehicle" => out.push_str("<h2>About this vehicle</h2>"),
            "advanced" => out.push_str("<h2>Advanced details</h2>"),
            "extras" => {
                let open = if ["brand", "color"]
                    .iter()
                    .any(|key| !v["details"][*key].is_null())
                {
                    " open"
                } else {
                    ""
                };
                let _ = write!(
                    out,
                    r#"<details class="listing-extra"{open}><summary><span>More details<small>Include a brand and color to help buyers find this item.</small></span>{}</summary>{}{}</details>"#,
                    icon("m6 9 6 6 6-6"),
                    detail("brand")?,
                    detail("color")?
                );
            }
            "benefits" => {
                out.push_str("<h2>Benefits and extras</h2>");
                out.push_str(&detail(key)?);
            }
            _ => out.push_str(&detail(key)?),
        }
    }
    let _ = write!(
        out,
        r#"</div><div class="listing-submit"><p role="status"></p><button type="submit" disabled>{submit}</button></div></form>
    <aside class="listing-preview" aria-label="Preview"><h2>Preview</h2>
    <div><div class="listing-picture"><strong>Your listing preview</strong><small>Add photos to see your listing here.</small></div>
    <div class="listing-copy"><h3 data-preview-title>{title}</h3><strong data-preview-price></strong><small data-preview-place></small><dl></dl><h4>Description</h4><p data-preview-description></p></div></div></aside>
    </div><script defer src="/assets/forms.js"></script></section>"#
    );
    Ok(out)
}

pub(super) async fn editor(app: &App, user: i32, p: &Params) -> Result<Response> {
    let db = app.db().await?;
    let html = if let Some(edit) = p.get("edit") {
        let n = edit.parse::<i32>().map_err(|_| BAD)?;
        let row=db.query_opt(r#"SELECT row_to_json(l) FROM (SELECT id,title,kind,price,description,details,photos,video,"locationName","locationLatitude","locationLongitude"
         FROM "Listing" WHERE id=$1 AND "userId"=$2 AND "utcDeletedDateTime" IS NULL) l"#,&[&n,&user]).await.map_err(db_error)?.ok_or(MISSING)?;
        let v: Value = row.get(0);
        form(field(&v, "kind"), &v)?
    } else {
        let row=db.query_one(r#"SELECT row_to_json(u) FROM (SELECT "locationName","locationLatitude","locationLongitude" FROM "User" WHERE id=$1) u"#,&[&user]).await.map_err(db_error)?;
        render_form(
            p.get("new").map(String::as_str).ok_or(BAD)?,
            &row.get::<_, Value>(0),
            p.get("type").is_some_and(|t| t == "listing"),
        )?
    };
    Ok(doc("Marketplace", "", &html).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listing_picker_links_to_create_and_management_routes() {
        let create = picker(true);
        let manager = picker(false);
        assert!(manager.contains("Create your first listing"));
        assert!(!manager.contains("<details"));
        assert!(create.contains(r#"href="/create?type=listing" aria-current="page""#));
        for (kind, _, _, _) in TYPES {
            assert!(create.contains(&format!("/create?type=listing&amp;kind={kind}")));
            assert!(manager.contains(&format!("/listings?new={kind}")));
            let html = render_form(kind, &Value::Null, true).unwrap();
            assert!(html.contains(r#"aria-controls="listing-places""#));
            assert!(html.contains(r#"role="combobox""#));
            assert!(html.contains("data-location-manual"));
            assert_eq!(
                html.matches("data-detail=").count(),
                items(&FIELDS, kind).len()
            );
            assert_eq!(html.contains("data-listing-video"), kind != "job");
            assert_eq!(
                html.contains(r#"<select multiple data-detail="benefits""#),
                kind == "job"
            );
        }
    }

    #[test]
    fn location_escapes_user_input_and_preserves_numeric_coordinates() {
        let body = location(
            &json!({"locationName":"<T>\"","locationLatitude":12.3,"locationLongitude":-4.56}),
            "item",
        );
        assert!(!body.contains("<T>"));
        assert!(body.contains("value=\"-4.56\""));
        assert!(body.contains("data-listing-locate"));
    }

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

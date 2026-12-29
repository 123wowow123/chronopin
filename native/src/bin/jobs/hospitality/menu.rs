//! Parse verified promotional menus without presenting regular prices as sale prices.
use super::*;
use regex::Regex;
fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map(Vec::as_slice).unwrap_or_default()
}
fn price(row: &Value) -> Option<Value> {
    let n = row["price"]
        .as_f64()
        .or_else(|| row["price"].as_str()?.trim().parse().ok())?;
    if n > 0. && n < 1000. {
        Some(if n.fract() == 0. {
            json!(n as u32)
        } else {
            json!(n)
        })
    } else {
        None
    }
}
fn parse_menu(menu: &Value) -> Result<Value> {
    let happy = Regex::new(r"(?i)(happy|social|golden)[\s-]*hour")?;
    let portion = Regex::new(r"(?i)happy[\s-]*hour\s*[-–:]?\s*")?;
    let skip = Regex::new(r"(?i)brunch|dinner|lunch|regular menu")?;
    let regular = Regex::new(r"(?i)regular|dinner|lunch|brunch|taco tuesday")?;
    let mixed = Regex::new(r"(?i)à la carte|a la carte|bar menu|dinner|brunch|lunch")?
        .is_match(field(menu, "title"));
    let strip = Regex::new(r"<[^>]+>|[\*\^]+")?;
    let clean = |v: &Value| strip.replace_all(field(v, "title"), "").trim().to_string();
    let reduction = Regex::new(r"(?i)\$(\d+(?:\.\d+)?)\s*off")?;
    let half = Regex::new(r"(?i)half[\s-]*(?:price|off)|1/2\s*off|50%\s*off")?;
    let mut text = field(menu, "description").to_owned();
    let sections = rows(&menu["sections"])?;
    let first = sections
        .iter()
        .position(|s| happy.is_match(field(s, "title")));
    let mut flattened = Vec::new();
    for (index, section) in sections.iter().enumerate() {
        let title = field(section, "title");
        let terms = format!("{title} {}", field(section, "description"));
        text.push(' ');
        text.push_str(&terms);
        if first.is_some_and(|i| index < i) || skip.is_match(title) && !happy.is_match(title) {
            continue;
        }
        let mut category = clean(section);
        if category.is_empty() {
            category = "Specials".into()
        }
        let discount = reduction
            .captures(&terms)
            .map(|c| format!("${} off regular price", &c[1]))
            .or_else(|| {
                half.is_match(&terms)
                    .then(|| "50% off regular price".to_string())
            });
        for item in list(section, "items") {
            let name = clean(item);
            if name.is_empty() {
                continue;
            }
            let options = list(item, "variationGroups")
                .iter()
                .flat_map(|g| list(g, "items"))
                .collect::<Vec<_>>();
            let explicit = options.iter().any(|v| happy.is_match(field(v, "title")));
            if !explicit {
                if mixed && first.is_none() {
                    continue;
                }
                if let Some(label) = &discount {
                    flattened.push(json!({"category":category,"name":name,"priceLabel":label}));
                    continue;
                }
                if let Some(cost) = price(item) {
                    flattened.push(json!({"category":category,"name":name,"price":cost}));
                    continue;
                }
            }
            for v in options {
                let title = field(v, "title");
                if explicit && !happy.is_match(title) || !explicit && regular.is_match(title) {
                    continue;
                }
                if let Some(cost) = price(v) {
                    let part = clean(v);
                    let part = portion.replace(&part, "");
                    let part = part.trim();
                    let label = if part.is_empty() {
                        name.clone()
                    } else {
                        format!("{name} — {part}")
                    };
                    flattened.push(json!({"category":category,"name":label,"price":cost}));
                }
            }
        }
    }
    let mut unique: Vec<Value> = vec![];
    let mut seen = BTreeMap::new();
    for item in flattened {
        let key = (item["category"].to_string(), item["name"].to_string());
        let index = *seen.entry(key).or_insert(unique.len());
        if index == unique.len() {
            unique.push(item)
        } else {
            unique[index] = item
        }
    }
    let drink = Regex::new("(?i)cocktail|wine|beer|draft|drink|liquor|spirit|beverage|sake")?;
    unique.sort_by_key(|i| drink.is_match(field(i, "category")));
    let count = unique.len();
    let mut words = 0;
    unique.retain(|i| {
        words += field(i, "name").split_whitespace().count();
        words <= 140
    });
    let mut conditions = vec![];
    let fees = Regex::new(
        r"(?i)(\d+(?:\.\d+)?)%\s+(?:[\w-]+\s+){0,3}surcharge|surcharge\s+(?:of\s+)?(\d+(?:\.\d+)?)%",
    )?;
    for cap in fees.captures_iter(&text) {
        let n = cap.get(1).or_else(|| cap.get(2)).unwrap().as_str();
        let note = format!("Published menu lists a {n}% surcharge.");
        if !conditions.contains(&note) {
            conditions.push(note)
        }
    }
    if !conditions.is_empty()
        && text
            .to_lowercase()
            .contains("request to have this taken off")
    {
        conditions.push("The published surcharge can be removed on request.".into())
    }
    let both = Regex::new(r"(?i)bar\s*(?:&|and|\+)\s*patio")?.is_match(&text);
    for (pattern, note) in [
        (
            r"(?i)dine[\s-]*in only|not available for take out",
            "Dine-in only.",
        ),
        if both {
            (".*", "Available in the bar and patio.")
        } else {
            (
                "(?i)bar only|served in the bar|at the bar|in bar only|bar seats|bar areas",
                "Available in the bar.",
            )
        },
        ("(?i)patio only", "Patio seating only."),
        ("(?i)weather permitting", "Subject to suitable weather."),
    ] {
        if Regex::new(pattern)?.is_match(&text) {
            conditions.push(note.into())
        }
    }
    Ok(json!({"items":unique,"full":count==unique.len()&&!mixed,"conditions":conditions}))
}
pub(super) fn run(f: &Flags) -> Result<()> {
    let result = parse_menu(&read(f.get("file").ok_or("Pass --file FILE")?)?)?;
    if let Some(path) = f.get("out") {
        save(path, &result)?
    } else {
        println!("{result}")
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_prices() -> Result<()> {
        let menu = json!({"title":"À la Carte & Happy Hour Menu","sections":[{"title":"Food","items":[{"title":"Edamame","price":5,"variationGroups":[{"items":[{"title":"Happy Hour","price":"4"}]}]},{"title":"Crab cake","price":"23","variationGroups":[{"items":[{"title":"Regular","price":"23"},{"title":"Happy Hour","price":"20"}]}]},{"title":"Taco","price":3,"variationGroups":[{"items":[{"title":"Taco Tuesday","price":"2"}]}]},{"title":"Regular-only dish","price":"9"}]}]});
        let result = parse_menu(&menu)?;
        assert_eq!(
            result["items"],
            json!([{"name":"Edamame","category":"Food","price":4},{"name":"Crab cake","category":"Food","price":20}])
        );
        assert_eq!(result["full"], false);
        Ok(())
    }
    #[test]
    fn portions_and_promos() -> Result<()> {
        let menu = json!({"title":"Happy Hour","sections":[{"title":"Food","items":[{"title":"Oysters","variationGroups":[{"items":[{"title":"Half dozen","price":"16"},{"title":"Dozen","price":"32"}]}]},{"title":"Unknown price"},{"title":"Placeholder","price":0},{"title":"Market price","price":"MP"}]},{"title":"Burgers","description":"$5 off","items":[{"title":"Burger","price":22}]},{"title":"1/2 Off Pizza","items":[{"title":"Margherita","price":"20"}]}]});
        let result = parse_menu(&menu)?;
        assert_eq!(
            result["items"],
            json!([{"name":"Oysters — Half dozen","category":"Food","price":16},{"name":"Oysters — Dozen","category":"Food","price":32},{"name":"Burger","category":"Burgers","priceLabel":"$5 off regular price"},{"name":"Margherita","category":"1/2 Off Pizza","priceLabel":"50% off regular price"}])
        );
        Ok(())
    }
    #[test]
    fn fees_and_service() -> Result<()> {
        let menu = json!({"title":"Happy Hour","sections":[{"title":"Brunch","items":[{"title":"Bottomless brunch","price":30}]},{"title":"Happy Hour Menu","description":"Dine-in only"},{"title":"Tapas","items":[{"title":"Deviled egg","price":"1.50"}]},{"title":"Surcharge","description":"A 3.5% surcharge is added to checks."}]});
        let result = parse_menu(&menu)?;
        assert_eq!(
            result["items"],
            json!([{"name":"Deviled egg","category":"Tapas","price":1.5}])
        );
        assert_eq!(
            result["conditions"],
            json!(["Published menu lists a 3.5% surcharge.", "Dine-in only."])
        );
        Ok(())
    }
}

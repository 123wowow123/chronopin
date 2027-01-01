use super::*;

static LABELS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/election-labels.json")).expect("election labels")
});

fn count(v: &Value, key: &str) -> u64 {
    v[key].as_u64().unwrap_or_default()
}
fn party(code: &str) -> &'static str {
    match code {
        "D" => "democrats",
        "R" => "republicans",
        _ => "independents",
    }
}
fn pct(value: &Value) -> String {
    value
        .as_f64()
        .map(|n| format!("{n:.1}"))
        .unwrap_or_else(|| "—".into())
}

// SVG keeps the split, the uncalled segment and the majority marker proportional
// at mobile widths. Counts are also printed as text outside each chart.
fn bar(out: &mut String, d: u64, r: u64, total: u64, majority: f64) {
    if total == 0 {
        return;
    }
    let _ = write!(
        out,
        r#"<svg class="seat-bar" aria-hidden="true" viewBox="0 0 {total} 12" preserveAspectRatio="none"><rect class="democrats" width="{d}" height="12"/><rect class="republicans" x="{}" width="{r}" height="12"/><path d="M{majority} 0V12" vector-effect="non-scaling-stroke"/></svg>"#,
        total.saturating_sub(r)
    );
}

struct Text(&'static Value);
impl Text {
    fn get(&self, k: &str) -> &str {
        field(self.0, k)
    }
    fn t(&self, k: &str) -> String {
        esc(self.get(k))
    }
    fn n(&self, k: &str, n: u64) -> String {
        self.t(k).replace("{count}", &n.to_string())
    }
}

fn chamber(out: &mut String, data: &Value, key: &str, t: &Text, compact: bool) {
    let c = &data[key];
    let d = count(c, "democrats");
    let r = count(c, "republicans");
    let majority = count(c, "majority");
    let senate = key == "senate";
    let uncalled = if senate {
        items(c, "races")
            .iter()
            .filter(|race| race["winner"].is_null())
            .count() as u64
    } else {
        items(c, "states")
            .iter()
            .map(|s| count(s, "uncalled"))
            .sum()
    };
    let _ = write!(out, r#"<article><div><h2>{}</h2>"#, t.t(key));
    if let Some(code) = c["projectedWinner"].as_str() {
        let _ = write!(
            out,
            "<small>{}</small>",
            t.t("projected").replace("{party}", &t.t(party(code)))
        );
    }
    out.push_str("</div>");
    bar(out, d, r, if senate { 100 } else { 435 }, majority as f64);
    let note = if uncalled > 0 {
        t.n("uncalledCount", uncalled)
    } else {
        t.n("majorityNeeded", majority)
    };
    let _ = write!(
        out,
        r#"<div class="seat-count"><b class="democrats">{} {d}</b><small>{note}</small><b class="republicans">{} {r}</b></div>"#,
        t.t("democrats"),
        t.t("republicans")
    );
    if compact {
        out.push_str("</article>");
        return;
    }
    if senate {
        let flips = items(c, "races")
            .iter()
            .filter(|race| race["flip"] == true)
            .count() as u64;
        let _ = write!(out, "<p>{}</p>", t.n("democratsFlipped", flips));
    } else {
        for (name, label) in [
            ("democraticFlips", "democratsFlipped"),
            ("republicanFlips", "republicansFlipped"),
        ] {
            if let Some(n) = c[name].as_u64() {
                let _ = write!(out, "<p>{}</p>", t.n(label, n));
            }
        }
        if let Some(est) = c.get("estimate").filter(|e| e.is_object()) {
            let _ = write!(
                out,
                "<p>{}</p>",
                t.t("estimate")
                    .replace("{d}", &count(est, "democrats").to_string())
                    .replace("{r}", &count(est, "republicans").to_string())
            );
        }
    }
    let _ = write!(
        out,
        "<small>{}</small></article>",
        t.t("source")
            .replace("{time}", &esc(field(&data["updated"], key)))
    );
}

fn senate(out: &mut String, rows: &[Value], t: &Text) {
    let _ = write!(
        out,
        r#"<h2 id="senate-races">{}</h2><div class="race-table" role="region" aria-labelledby="senate-races" tabindex="0"><table><thead><tr><th>{}</th><th>{}</th><th>{} / {}</th><th>{}</th></tr></thead><tbody>"#,
        t.t("senateRaces"),
        t.t("state"),
        t.t("winner"),
        t.t("democrats"),
        t.t("republicans"),
        t.t("inColumn")
    );
    for race in rows {
        let _ = write!(out, "<tr><th scope=\"row\">{}", esc(field(race, "state")));
        for (flag, label) in [("special", "special"), ("flip", "flipped")] {
            if race[flag] == true {
                let _ = write!(out, " <small>{}</small>", t.t(label));
            }
        }
        let candidates = items(race, "candidates");
        let winner = candidates
            .iter()
            .find(|c| c["party"] == race["winner"])
            .map(|c| esc(field(c, "name")))
            .unwrap_or_else(|| t.t("uncalled"));
        let _ = write!(
            out,
            r#"</th><td class="{}">{winner}</td><td>"#,
            party(field(race, "winner"))
        );
        for (i, c) in candidates.iter().enumerate() {
            if i > 0 {
                out.push_str(" · ")
            }
            let _ = write!(
                out,
                r#"<span class="{}">{}</span> {}%"#,
                party(field(c, "party")),
                esc(field(c, "name")),
                pct(&c["pct"])
            );
        }
        let _ = write!(
            out,
            "</td><td>{}</td></tr>",
            if race["pctIn"].is_number() {
                t.t("pctIn").replace("{pct}", &pct(&race["pctIn"]))
            } else {
                String::new()
            }
        );
    }
    out.push_str("</tbody></table></div>");
}

fn house(out: &mut String, house: &Value, t: &Text) {
    let _ = write!(
        out,
        r#"<h2 id="house-battlegrounds">{}</h2><div class="districts">"#,
        t.t("houseBattlegrounds")
    );
    for b in items(house, "battlegrounds") {
        let _ = write!(
            out,
            "<article><b>{} · {}</b>",
            esc(field(b, "state")),
            t.t("district")
                .replace("{n}", &count(b, "district").to_string())
        );
        for name in ["winner", "other"] {
            let _ = write!(
                out,
                r#"<div class="{}"><span>{}</span><span>{}%</span></div>"#,
                party(field(b, &format!("{name}Party"))),
                esc(field(b, name)),
                pct(&b[format!("{name}Pct")])
            );
        }
        let d = b["winnerPct"].as_f64().unwrap_or_default().clamp(0., 100.);
        let r = b["otherPct"].as_f64().unwrap_or_default().clamp(0., 100.);
        let _ = write!(
            out,
            r#"<svg class="seat-bar" aria-hidden="true" viewBox="0 0 100 12" preserveAspectRatio="none"><rect class="{}" width="{d}" height="12"/><rect class="{}" x="{}" width="{r}" height="12"/></svg></article>"#,
            party(field(b, "winnerParty")),
            party(field(b, "otherParty")),
            100. - r
        );
    }
    let _ = write!(
        out,
        r#"</div><h2 id="house-states">{}</h2><div class="seat-states">"#,
        t.t("houseByState")
    );
    for s in items(house, "states") {
        let seats = count(s, "seats");
        let d = count(s, "democrats");
        let r = count(s, "republicans");
        let _ = write!(
            out,
            "<article><div><b>{}</b><small>{}</small></div>",
            esc(field(s, "state")),
            t.n("seatsOf", seats)
        );
        bar(out, d, r, seats, seats as f64 / 2.);
        let _ = write!(
            out,
            r#"<div><span class="democrats"><span class="sr">{}</span> {d}</span>"#,
            t.t("democrats")
        );
        if count(s, "uncalled") > 0 {
            let _ = write!(
                out,
                "<small>{}</small>",
                t.n("uncalledCount", count(s, "uncalled"))
            );
        }
        let _ = write!(
            out,
            r#"<span class="republicans"><span class="sr">{}</span> {r}</span></div></article>"#,
            t.t("republicans")
        );
    }
    out.push_str("</div>");
}

pub(in crate::pages) fn sidebar(out: &mut String, text: &str) {
    let mut election = false;
    let mut years = Vec::new();
    for word in text.split(|c: char| !c.is_alphanumeric() && c != '_') {
        if word.eq_ignore_ascii_case("election") || word.eq_ignore_ascii_case("elections") {
            election = true;
        } else if word.len() == 4
            && let Ok(year @ 1900..=2099) = word.parse::<u64>()
        {
            years.push(year);
        }
    }
    if !election {
        return;
    }
    let Some(data) = items(&ELECTIONS, "years")
        .iter()
        .filter(|v| years.is_empty() || years.contains(&count(v, "year")))
        .max_by_key(|v| count(v, "year"))
    else {
        return;
    };
    let t = Text(
        LABELS
            .get(locale::current().unwrap_or("en"))
            .unwrap_or(&LABELS["en"]),
    );
    let year = count(data, "year");
    let title = t.t("title").replace("{year}", &year.to_string());
    let _ = write!(
        out,
        r#"<section class="company-panel" data-election-panel><h2><a href="/election/{year}">{title}</a></h2>"#
    );
    for key in ["senate", "house"] {
        chamber(out, data, key, &t, true);
    }
    let _ = write!(
        out,
        r#"<small>{}</small><div><a href="/election/{year}">{}</a>"#,
        t.t("source")
            .replace("{time}", &esc(field(&data["updated"], "house"))),
        t.t("fullResults").replace("{year}", &year.to_string())
    );
    if let Some(id) = data["pins"]["hub"].as_i64() {
        let _ = write!(out, r#"<a href="/pin/{id}">{}</a>"#, t.t("thread"));
    }
    out.push_str("</div></section>");
}

#[test]
fn search_panel_respects_election_terms_and_named_year() {
    let mut html = String::new();
    sidebar(&mut html, "reelection");
    sidebar(&mut html, "election 2099");
    assert!(html.is_empty());
    sidebar(&mut html, "US Elections (2026)");
    assert!(html.contains("/election/2026"));
    assert_eq!(html.matches("seat-bar").count(), 2);
    assert!(html.contains("/pin/"));
}

pub(super) async fn page(Path(year): Path<i32>) -> Result<Html<String>> {
    let data = items(&ELECTIONS, "years")
        .iter()
        .find(|v| v["year"] == year)
        .ok_or(MISSING)?;
    let t = Text(
        LABELS
            .get(locale::current().unwrap_or("en"))
            .unwrap_or(&LABELS["en"]),
    );
    let title = t.get("title").replace("{year}", &year.to_string());
    let mut out = format!(
        r#"<div class="catalog election" data-landing><div class="catalog-inner"><nav class="catalog-wordmark"><a href="/election/{year}"><span aria-hidden="true">✳</span>{}</a>"#,
        t.t("wordmark")
    );
    for (key, label) in [("hub", "thread"), ("senate", "senate")] {
        if let Some(id) = data["pins"][key].as_i64() {
            let _ = write!(out, r#"<a href="/pin/{id}">{}</a>"#, t.t(label));
        }
    }
    let _ = write!(
        out,
        r#"</nav><header class="catalog-hero"><div><strong>{}</strong><h1>{}</h1><p>{}</p></div></header><section class="chambers">"#,
        t.t("eyebrow"),
        esc(&title),
        t.t("description")
            .replace("{site}", "Chronopin")
            .replace("{year}", &year.to_string())
    );
    chamber(&mut out, data, "senate", &t, false);
    chamber(&mut out, data, "house", &t, false);
    out.push_str("</section>");
    senate(&mut out, items(&data["senate"], "races"), &t);
    house(&mut out, &data["house"], &t);
    let source = &data["source"];
    let _ = write!(
        out,
        r#"<h2 id="election-sources">{}</h2><p>{}</p>"#,
        t.t("sources"),
        esc(field(source, "label"))
    );
    for name in ["senate", "house"] {
        let url = field(source, &format!("{name}Url"));
        if safe_url(url) {
            let _ = write!(
                out,
                r#"<a href="{}" target="_blank" rel="noopener noreferrer">{}</a> "#,
                esc(url),
                t.t(name)
            );
        }
    }
    out.push_str("</div></div>");
    Ok(doc(&title, "", &out))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn archive_charts_keep_labels_and_every_state() {
        let page = page(Path(2026)).await.unwrap().0;
        assert_eq!(page.matches("class=\"seat-bar\"").count(), 80);
        assert!(page.contains("House battlegrounds") && page.contains("District 1"));
        assert!(page.contains("Alabama") && page.contains("100.0% in"));
        for labels in LABELS.as_object().unwrap().values() {
            assert_eq!(labels.as_object().unwrap().len(), 31);
        }
    }
}

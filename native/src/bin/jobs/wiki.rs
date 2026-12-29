use super::*;
use unicode_normalization::UnicodeNormalization;
const ROOT: &str = "https://www.chronopin.com";
const NOTICE: &str = "A sector match identifies a possible conflict for further review. It does not establish wrongdoing. Membership reflects current seats.";
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn cell(v: &Value) -> String {
    if v.is_null() {
        String::new()
    } else if let Some(s) = v.as_str() {
        s.replace('|', "/").replace(['\n', '\r'], " ")
    } else {
        v.to_string()
    }
}
fn items(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn segment(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}
fn slug(name: &str) -> String {
    let latin = name
        .nfkd()
        .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
        .collect::<String>()
        .to_lowercase();
    let slug = latin
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if slug.is_empty() {
        segment(
            &name
                .to_lowercase()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join("-"),
        )
    } else {
        slug
    }
}
#[derive(Default)]
struct Page {
    title: String,
    body: Vec<String>,
    sources: Vec<Value>,
}
impl Page {
    fn cite(&mut self, url: &str, label: &str) -> String {
        if !reqwest::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "https" | "http")) {
            return String::new();
        }
        let n = if let Some(i) = self.sources.iter().position(|s| s["url"] == url) {
            i + 1
        } else {
            let n = self.sources.len() + 1;
            self.sources.push(json!({"ref":n,"url":url,"title":label}));
            n
        };
        format!("[^s{n}]")
    }
    fn line(&mut self, s: impl Into<String>) {
        self.body.push(s.into())
    }
    fn section(&mut self, s: &str) {
        self.line(format!("\n## {s}\n"))
    }
    fn finish(mut self, kind: &str, description: &str, resource: &str, tags: Vec<&str>) -> Value {
        let mut citations = vec![];
        if !self.sources.is_empty() {
            self.section("Sources");
            for (i, src) in self.sources.iter().enumerate() {
                let key = format!("s{}", i + 1);
                self.body.push(format!(
                    "[^{key}]: {}. {}",
                    text(&src["title"]),
                    text(&src["url"])
                ));
                citations.push(json!({"id":key,"resource":src["url"],"title":src["title"]}));
            }
        }
        let generator = if kind == "Organization" {
            "chronopin-company-wiki/1"
        } else {
            "chronopin-gov-wiki/1"
        };
        let page = format!(
            "---\ntype: {kind}\ntitle: {}\ndescription: {}\nresource: {}\ntags: {}\nsources: {}\ngenerated: {}\n---\n\n# {}\n\n{}\n",
            json!(self.title),
            json!(description.chars().take(200).collect::<String>()),
            json!(resource),
            json!(tags),
            json!(citations),
            json!({"by":generator,"at":chrono::Utc::now()}),
            self.title,
            self.body.join("\n")
        );
        json!({"page":page,"title":self.title,"sources":self.sources})
    }
}
fn company(c: &Value) -> Value {
    let name = text(&c["name"]);
    let mut page = Page {
        title: name.into(),
        ..Page::default()
    };
    let mut tags = vec!["company"];
    let description = c["description"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(name);
    let wiki = page.cite(text(&c["wikiUrl"]), &format!("{name} on Wikipedia"));
    page.line(format!("{description}{wiki}"));
    let ticker = text(&c["ticker"]);
    let mut facts = vec![];
    if !ticker.is_empty() {
        facts.push(format!("- Ticker {ticker}"))
    }
    if let Some(hq) = c["hqAddress"].as_str() {
        facts.push(format!("- Headquarters in {hq}"))
    }
    if let Some(cap) = c["marketCap"].as_f64() {
        facts.push(format!(
            "- Market capitalization of ${:.1} billion",
            cap / 1e9
        ))
    }
    if let Some(parent) = c["parent"].as_str() {
        let link = page.cite(text(&c["parentWiki"]), &format!("{parent} on Wikipedia"));
        facts.push(format!("- Parent company {parent}{link}"))
    }
    if let Some(url) = c["websiteUrl"].as_str() {
        let link = page.cite(url, &format!("{name} website"));
        facts.push(format!("- Website {url}{link}"))
    }
    if !facts.is_empty() {
        page.section("Facts");
        page.body.extend(facts)
    }
    if let Some(sector) = c["sector"].as_str() {
        tags.push(sector);
        page.section("Sector");
        if let Some(cik) = c["cik"].as_i64().filter(|_| c["how"] == "sic") {
            let edgar = page.cite(
                &format!("https://www.sec.gov/edgar/browse/?CIK={cik}"),
                "SEC EDGAR",
            );
            let sic=page.cite("https://www.sec.gov/search-filings/standard-industrial-classification-sic-code-list","SEC SIC code list");
            page.line(format!(
                "**{sector}** from SEC code {} {}{edgar}{sic}.",
                cell(&c["sic"]),
                text(&c["sicLabel"])
            ));
        } else {
            let basis = if c["how"] == "manual" {
                "the company's main business"
            } else {
                "the holding's name"
            };
            page.line(format!("**{sector}** based on {basis}."));
        }
        page.line(NOTICE);
    }
    if !items(&c["executives"]).is_empty() {
        page.section("Leadership");
        for e in items(&c["executives"]) {
            page.line(format!("- {}, {}", text(&e["name"]), text(&e["title"])))
        }
    }
    let trades = &c["trades"];
    if trades["count"].as_i64().is_some_and(|n| n > 0) {
        page.section("Disclosed trades");
        page.line(format!("{} trades in {ticker} by {} officials from {} to {}. Reports show ranges and may be filed up to 45 days later.",trades["count"],trades["people"],text(&trades["first"]),text(&trades["last"])));
        for committee in items(&c["committees"]) {
            let title = text(&committee["name"]);
            let cite = page.cite(
                &format!(
                    "{ROOT}/api/committees/{}/wiki?path=page",
                    text(&committee["id"])
                ),
                title,
            );
            page.line(format!("- Oversight by {title}{cite}"));
        }
    }
    page.finish(
        "Organization",
        description,
        &format!("{ROOT}/company/{}", slug(name)),
        tags,
    )
}
fn committee(c: &Value, about: &Value) -> Value {
    let id = text(&c["id"]);
    let name = text(&c["name"]);
    let chamber = text(&c["chamber"]);
    let mut page = Page {
        title: name.into(),
        ..Page::default()
    };
    let def = page.cite(
        "https://unitedstates.github.io/congress-legislators/committees-current.json",
        "Current congressional committees",
    );
    let members = page.cite(
        "https://unitedstates.github.io/congress-legislators/committee-membership-current.json",
        "Current committee membership",
    );
    let intro = c["parent"]
        .as_str()
        .map(|parent| format!("A subcommittee of {parent}"))
        .unwrap_or_else(|| format!("A {chamber} committee of the U.S. Congress"));
    page.line(format!("{intro} with identifier {id}{def}."));
    if let Some(s) = about[id].as_str() {
        page.line(s)
    }
    page.section("Oversight");
    let sectors = items(&c["sectors"]).iter().map(text).collect::<Vec<_>>();
    if sectors.is_empty() {
        page.line("No single sector assigned.")
    } else {
        page.line(format!(
            "Chronopin associates this committee with {}.",
            sectors.join(", ")
        ))
    }
    page.section(&format!("Members ({})", items(&c["members"]).len()));
    for m in items(&c["members"]) {
        let title = m["title"]
            .as_str()
            .map(|t| format!(", {t}"))
            .unwrap_or_default();
        page.line(format!(
            "- [{}](/person/{}){title}{members}",
            text(&m["name"]),
            segment(text(&m["slug"]))
        ));
    }
    if !items(&c["subs"]).is_empty() {
        page.section("Subcommittees");
        for sub in items(&c["subs"]) {
            page.line(format!(
                "- {} ({}), {} members",
                text(&sub["name"]),
                text(&sub["id"]),
                sub["count"]
            ))
        }
    }
    if c["flagged"]["trades"].as_i64().is_some_and(|n| n > 0) {
        page.section("Possible conflicts of interest");
        page.line(format!(
            "{} trades by {} members match sectors the committee oversees. {NOTICE}",
            c["flagged"]["trades"], c["flagged"]["people"]
        ));
        for t in items(&c["top"]) {
            page.line(format!("- {} ({})", text(&t["asset"]), t["n"]))
        }
    }
    let mut tags = vec!["committee", chamber];
    tags.extend(sectors);
    page.finish(
        "Committee",
        about[id].as_str().unwrap_or(name),
        &format!("{ROOT}/api/committees/{id}/wiki?path=page"),
        tags,
    )
}
fn filing(data: &Value) -> Value {
    let rows = items(data);
    let head = &rows[0];
    let who = text(&head["filer"]);
    let chamber = text(&head["chamber"]);
    let kind = match chamber {
        "house" => "House",
        "senate" => "Senate",
        _ => "OGE Form 278-T",
    };
    let title = format!(
        "{kind} periodic transaction report {} - {who}",
        text(&head["filingId"])
    );
    let mut page = Page {
        title: title.clone(),
        ..Page::default()
    };
    let resource = text(&head["sourceUrl"]);
    let src = page.cite(resource, &title);
    let when = head["filedDate"]
        .as_str()
        .map(|s| format!(" on {s}"))
        .unwrap_or_default();
    page.line(format!("Filed{when} by [{who}](/person/{}){src}. It lists {} trades. Amounts are ranges and reports may be filed up to 45 days later.",segment(text(&head["slug"])),rows.len()));
    page.section("Trades");
    page.line("| Date | Asset | Ticker | Type | Amount | Sector | Possible conflict |");
    page.line("| --- | --- | --- | --- | --- | --- | --- |");
    let mut flagged = 0;
    for row in rows {
        let range = match (row["amountLow"].as_f64(), row["amountHigh"].as_f64()) {
            (Some(a), Some(b)) => format!("${a:.0} – ${b:.0}"),
            (Some(a), None) => format!("${a:.0}+"),
            (None, Some(b)) => format!("Up to ${b:.0}"),
            _ => String::new(),
        };
        let names = items(&row["conflicts"])
            .iter()
            .map(cell)
            .collect::<Vec<_>>();
        if !names.is_empty() {
            flagged += 1;
        }
        page.line(format!(
            "| {} |",
            [
                cell(&row["txDate"]),
                cell(&row["asset"]),
                cell(&row["ticker"]),
                cell(&row["txType"]),
                range,
                cell(&row["sector"]),
                names.join(", ")
            ]
            .join(" | ")
        ));
    }
    let mut tags = vec!["trade-filing", chamber];
    if flagged != 0 {
        tags.push("possible-conflict");
        page.section("Possible conflicts of interest");
        page.line(format!(
            "{flagged} of {} trades match sectors overseen by a committee {who} sits on. {NOTICE}",
            rows.len()
        ));
    }
    page.finish(
        "Report",
        &format!("{who}, {} trades", rows.len()),
        resource,
        tags,
    )
}
pub(super) async fn run(db: &mut Client, cmd: &str, args: &[String]) -> Result<()> {
    let companies = cmd == "companies:wiki";
    let f = if companies {
        parse(args, &["dry-run"], &["id"])?
    } else {
        parse(args, &["dry-run", "committees", "filings"], &[])?
    };
    let dry = f.contains_key("dry-run");
    let tx = db.transaction().await?;
    if companies {
        let sectors: Value = serde_json::from_str(include_str!("ticker_sectors.json"))?;
        let only = f.get("id").map(|s| s.parse::<i32>()).transpose()?;
        let rows = tx
            .query(include_str!("company_facts.sql"), &[&only, &sectors])
            .await?;
        for row in &rows {
            let id: i32 = row.get(0);
            let data = company(&row.get(1));
            if !dry {
                tx.execute(r#"INSERT INTO "CompanyWiki" ("companyId",page,sources,"wikiVersion","utcBuiltDateTime") VALUES ($1,$2,$3,1,now())
 ON CONFLICT ("companyId") DO UPDATE SET page=excluded.page,sources=excluded.sources,"wikiVersion"=1,"utcBuiltDateTime"=now()"#,&[&id,&data["page"].as_str(),&data["sources"]]).await?;
            }
        }
        println!(
            "{} company wikis {}",
            rows.len(),
            if dry { "checked" } else { "built" }
        );
    } else {
        let about: Value = serde_json::from_str(include_str!("committee_about.json"))?;
        let both = !f.contains_key("committees") && !f.contains_key("filings");
        for (kind, field, sql) in [
            (
                "committee",
                "committees",
                include_str!("committee_facts.sql"),
            ),
            ("filing", "filings", include_str!("filing_facts.sql")),
        ] {
            if !both && !f.contains_key(field) {
                continue;
            }
            let rows = tx.query(sql, &[]).await?;
            for row in &rows {
                let key: &str = row.get(0);
                let v: Value = row.get(1);
                let data = if kind == "committee" {
                    committee(&v, &about)
                } else {
                    filing(&v)
                };
                if !dry {
                    tx.execute(r#"INSERT INTO "GovWiki" (kind,key,title,page,sources,"wikiVersion","utcBuiltDateTime") VALUES ($1,$2,left($3,300),$4,$5,1,now())
 ON CONFLICT (kind,key) DO UPDATE SET title=excluded.title,page=excluded.page,sources=excluded.sources,"wikiVersion"=1,"utcBuiltDateTime"=now()"#,&[&kind,&key,&data["title"].as_str(),&data["page"].as_str(),&data["sources"]]).await?;
                }
            }
            println!(
                "{} {kind} wikis {}",
                rows.len(),
                if dry { "checked" } else { "built" }
            );
        }
    }
    tx.commit().await?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_deduplication() {
        let v = company(
            &json!({"name":"Démo & Co.","websiteUrl":"https://example.org","wikiUrl":"https://example.org","description":"A description","marketCap":1300000000.0}),
        );
        assert_eq!(items(&v["sources"]).len(), 1);
        assert!(text(&v["page"]).contains("/company/demo-co"));
        assert!(text(&v["page"]).contains("$1.3 billion"));
    }
    #[test]
    fn safe_tables() {
        let v = filing(
            &json!([{"asset":"A | B","conflicts":["Armed Services"],"chamber":"house","ticker":"XYZ","amountLow":1001,"amountHigh":15000}]),
        );
        assert!(text(&v["page"]).contains("A / B"));
        assert!(text(&v["page"]).contains("possible-conflict"));
        assert!(text(&v["page"]).contains(NOTICE));
    }
}

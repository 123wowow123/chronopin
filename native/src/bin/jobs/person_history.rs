use super::*;
use chrono::Datelike;
#[path = "person_sources.rs"]
mod provider;
pub(super) const MODES: &[&str] = &[
    "congress",
    "enrich",
    "education",
    "education-wiki",
    "salary-former",
    "salary-current",
    "former",
    "tenure",
    "salary",
    "laws",
];
const CRS: &str = "https://www.everycrsreport.com/files/2026-05-06_97-1011_f3f1ab82689feb24bc412b23307dc3c9522276f1.html";
fn rate(leader: &str) -> i64 {
    match leader.to_ascii_lowercase().as_str() {
        "speaker" => 223500,
        "majority leader" | "minority leader" | "president pro tempore" => 193400,
        _ => 174000,
    }
}
fn last_year(d: NaiveDate) -> i32 {
    d.year() - i32::from(d.ordinal() <= 3)
}
fn line(y: i32, role: &str, lead: &str, note: Option<&str>) -> Value {
    let house = if role == "senator" { "Senate" } else { "House" };
    let suffix = if lead.is_empty() {
        String::new()
    } else {
        format!(" ({lead})")
    };
    json!({"kind":"salary","label":format!("{house} salary{suffix}"),"year":y,"amount":rate(lead),"currency":"USD","sourceUrl":CRS,"note":note})
}
fn history(data: &Value, bio: &str, year: i32) -> Result<Vec<Value>> {
    let mut out: BTreeMap<i32, Value> = BTreeMap::new();
    for role in data["objects"]
        .as_array()
        .ok_or("Expected GovTrack objects")?
        .iter()
        .filter(|r| r["person"]["bioguideid"] == bio)
    {
        let start = shared::day(&role["startdate"]).ok_or("Bad GovTrack start")?;
        let end = shared::day(&role["enddate"]).ok_or("Bad GovTrack end")?;
        if end < start {
            return Err("Invalid GovTrack range".into());
        }
        for y in 2009.max(start.year())..=year.min(end.year()) {
            if !(start..=end).contains(&NaiveDate::from_ymd_opt(y, 7, 1).unwrap()) {
                continue;
            }
            let lead = role["leadership_title"].as_str().unwrap_or("");
            if out
                .get(&y)
                .and_then(|v| v["amount"].as_i64())
                .is_none_or(|amt| amt < rate(lead))
            {
                out.insert(y, line(y, required(role, "role_type")?, lead, None));
            }
        }
    }
    Ok(out.into_values().rev().collect())
}
fn field<'a>(b: &'a Value, key: &str) -> &'a str {
    b[key]["value"].as_str().unwrap_or("")
}
fn date(b: &Value, key: &str) -> Option<NaiveDate> {
    field(b, key).get(..10)?.parse().ok()
}
fn qid<'a>(b: &'a Value, k: &str) -> &'a str {
    field(b, k).rsplit('/').next().unwrap_or("")
}
fn tenure(rows: &[&Value]) -> Option<NaiveDate> {
    let mut terms = rows
        .iter()
        .filter_map(|b| Some((date(b, "start")?, date(b, "end").unwrap_or(NaiveDate::MAX))))
        .collect::<Vec<_>>();
    terms.sort_unstable();
    let (mut start, mut end) = *terms.first()?;
    for (a, b) in terms {
        if (a - end).num_days() > 120 {
            start = a
        }
        end = end.max(b)
    }
    Some(start)
}
fn level(d: &str) -> Option<u8> {
    static RX: LazyLock<Vec<Regex>> = LazyLock::new(|| {
        [
r"\bphd\b|doctor of philosophy|\bdphil\b|\bedd\b|doctor of (science|education|public|engineering|theology|ministry|business)",
r"juris doctor|\b(jd|md|ll[bm]|mba|m[ap][ap]?|ms|msc|med|mfa|mdiv)\b|doctor of (medicine|dental|osteopathic|veterinary|pharmacy|law)|bachelor of laws|master",
r"bachelor|\b(ba|bs|bsc|ab|bba|bfa|be)\b",r"associate"
].iter().map(|s|Regex::new(s).unwrap()).collect()
    });
    let d = d.to_lowercase().replace(". ", "").replace('.', "");
    RX.iter().position(|r| r.is_match(&d)).map(|i| 5 - i as u8)
}
fn infobox(text: &str) -> Vec<String> {
    static F: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^\s*\|\s*(alma_?mater|education)\s*=").unwrap());
    static STOP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*(\||\}\})").unwrap());
    static LINK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\[\[(?:[^\]|]*\|)?([^\]]*)\]\]").unwrap());
    static D: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\(([^()]{1,40})\)|\b(?:Bachelor of|Master of|Doctor of|Associate (?:of|in)) [A-Z][a-z]+(?: [A-Z][a-z]+)?|Juris Doctor").unwrap()
    });
    static CLEAN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?is)<ref.*?(?:</ref>|/>)|<[^>]+>|\{\{[^}]*\}\}").unwrap());
    let mut active = false;
    let mut out = vec![];
    for l in CLEAN.replace_all(text, " ").lines() {
        if F.is_match(l) {
            active = true
        } else if STOP.is_match(l) {
            active = false
        }
        if !active {
            continue;
        }
        for cap in D.captures_iter(&LINK.replace_all(l, "$1")) {
            let s = cap
                .get(1)
                .unwrap_or_else(|| cap.get(0).unwrap())
                .as_str()
                .replace(" and ", ",");
            for word in s.split([',', ';', '/', '&']) {
                let w = word.trim().trim_end_matches('.');
                if level(w).is_some() && !out.iter().any(|v| v == w) {
                    out.push(w.to_owned())
                }
            }
        }
    }
    out
}
fn law(v: &Value) -> Option<Value> {
    static RX: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)Became Public Law No:\s*([0-9]+-[0-9]+)").unwrap());
    let action = &v["latestAction"];
    let reference = RX.captures(action["text"].as_str()?)?;
    let ty = v["type"].as_str()?.to_ascii_uppercase();
    let path = match ty.as_str() {
        "HR" => "house-bill",
        "S" => "senate-bill",
        "HJRES" => "house-joint-resolution",
        "SJRES" => "senate-joint-resolution",
        _ => return None,
    };
    let number = v["number"]
        .as_str()
        .and_then(|s| s.parse::<u32>().ok())
        .or_else(|| u32::try_from(v["number"].as_u64()?).ok())?;
    let congress = v["congress"].as_u64()?;
    let prefix = v["policyArea"]["name"]
        .as_str()
        .map(|s| format!("Policy area: {s}. "))
        .unwrap_or_default();
    Some(
        json!({"kind":"law","title":text(&v["title"],400)?,"summary":format!("{prefix}Introduced as {ty} {number} in the {congress}th Congress."),"role":"sponsor","date":action["actionDate"],"reference":format!("Pub. L. {}",&reference[1]),"importance":3,"origin":"congress","sourceUrl":format!("https://www.congress.gov/bill/{congress}th-congress/{path}/{number}")}),
    )
}
fn bindings(data: &Value) -> Result<&Vec<Value>> {
    data["results"]["bindings"]
        .as_array()
        .ok_or_else(|| "Expected SPARQL results.bindings".into())
}
fn enrichment(rows: &[&Value]) -> Option<Value> {
    let b = *rows.first()?;
    let q = qid(b, "p");
    if !q.starts_with('Q') || q[1..].parse::<u64>().is_err() {
        return None;
    }
    let mut p = json!({"wikidataId":q,"wikiUrl":rows.iter().map(|b|field(b,"article")).find(|s|s.starts_with("https://en.wikipedia.org/wiki/"))});
    let mut labels = vec![];
    for b in rows {
        let label = field(b, "religionLabel").trim();
        if label.is_empty()
            || label
                .strip_prefix('Q')
                .is_some_and(|s| s.parse::<u64>().is_ok())
        {
            continue;
        }
        let label = match label.to_lowercase().as_str() {
            "catholicism" | "roman catholic" | "roman catholicism" | "catholic church" => {
                "Catholic"
            }
            _ => label,
        };
        if !labels.contains(&label) {
            labels.push(label)
        }
    }
    let specific = labels
        .iter()
        .copied()
        .filter(|s| {
            !["polity", "churches", "christianity", "protestantism"]
                .iter()
                .any(|k| s.to_lowercase().contains(k))
        })
        .collect::<Vec<_>>();
    if !specific.is_empty() {
        labels = specific
    }
    if !labels.is_empty() {
        p["religion"] = json!(labels[..labels.len().min(2)].join(", "));
        p["religionSourceUrl"] = json!(format!("https://www.wikidata.org/wiki/{q}"))
    }
    if let Some((_, file)) = field(b, "image").split_once("/Special:FilePath/")
        && !file.is_empty()
        && !file.contains(['?', '#', '/'])
    {
        p["photoUrl"] = json!(format!(
            "https://commons.wikimedia.org/wiki/Special:FilePath/{file}?width=480"
        ));
        p["photoCredit"] = json!(format!("Wikimedia Commons, File:{file}"));
    }
    Some(p)
}
fn former_profiles(data: &Value) -> Result<Vec<Value>> {
    let mut groups: BTreeMap<&str, Vec<&Value>> = BTreeMap::new();
    for row in bindings(data)? {
        groups.entry(qid(row, "p")).or_default().push(row)
    }
    let mut out = vec![];
    for (_, rows) in groups {
        if rows
            .iter()
            .any(|b| date(b, "end").is_none_or(|d| d > Utc::now().date_naive()))
        {
            continue;
        }
        let Some((position, role, office)) = [
            ("Q11696", "president", "President of the United States"),
            (
                "Q11699",
                "vice-president",
                "Vice President of the United States",
            ),
            ("Q4416090", "senator", "United States Senator"),
            (
                "Q13218630",
                "representative",
                "United States Representative",
            ),
        ]
        .into_iter()
        .find(|(pos, _, _)| rows.iter().any(|b| qid(b, "pos") == *pos)) else {
            continue;
        };
        let terms = rows
            .iter()
            .copied()
            .filter(|b| qid(b, "pos") == position)
            .collect::<Vec<_>>();
        let first = terms[0];
        let end = terms.iter().filter_map(|b| date(b, "end")).max().unwrap();
        let exec = matches!(role, "president" | "vice-president");
        if !exec && end.year() < 2015 {
            continue;
        }
        let start = if exec {
            terms.iter().filter_map(|b| date(b, "start")).min()
        } else {
            tenure(&terms)
        };
        let Some(mut p) = enrichment(&rows) else {
            continue;
        };
        let jurisdiction = if exec {
            "United States"
        } else {
            field(first, "seatLabel")
        };
        let party = field(first, "partyLabel").trim_end_matches(" Party");
        let name = field(first, "pLabel");
        if name.is_empty() || name == qid(first, "p") {
            continue;
        }
        p.as_object_mut().unwrap().extend(json!({"name":name,"role":role,"office":format!("Former {office}"),"jurisdiction":jurisdiction,"inOfficeSince":start,"leftOfficeDate":end,"birthDate":date(first,"birth"),"deathDate":date(first,"death"),"bioguideId":field(first,"bio"),"party":party}).as_object().unwrap().clone());
        out.push(p)
    }
    Ok(out)
}
fn patch(mode: &str, data: &Value, person: &Value) -> Result<Option<Value>> {
    let bio = person["bioguideId"].as_str().unwrap_or("");
    let wiki = person["wikiUrl"].as_str().unwrap_or("");
    let role = person["role"].as_str().unwrap_or("");
    match mode {
        "enrich" | "tenure" => {
            let rows = bindings(data)?
                .iter()
                .filter(|b| field(b, "bio") == bio)
                .collect::<Vec<_>>();
            if mode == "enrich" {
                return Ok(enrichment(&rows));
            }
            let pos = if role == "senator" {
                "Q4416090"
            } else {
                "Q13218630"
            };
            let chamber = rows
                .into_iter()
                .filter(|b| qid(b, "pos") == pos)
                .collect::<Vec<_>>();
            Ok(tenure(&chamber).map(|d| json!({"inOfficeSince":d})))
        }
        "education" | "education-wiki" => {
            let (degrees, source) = if mode == "education-wiki" {
                (infobox(data[wiki].as_str().unwrap_or("")), wiki.to_string())
            } else {
                let mut degrees = vec![];
                let mut source = String::new();
                for b in bindings(data)?
                    .iter()
                    .filter(|b| field(b, "article") == wiki)
                {
                    let q = qid(b, "p");
                    let degree = field(b, "degreeLabel").to_owned();
                    if q.strip_prefix('Q')
                        .is_some_and(|v| v.parse::<u64>().is_ok())
                        && level(&degree).is_some()
                        && !degrees.contains(&degree)
                    {
                        source = format!("https://www.wikidata.org/wiki/{q}");
                        degrees.push(degree)
                    }
                }
                (degrees, source)
            };
            Ok(degrees.iter().filter_map(|d|level(d)).max().map(|value|json!({"educationLevel":value,"educationNote":degrees.join("; "),"educationSourceUrl":source})))
        }
        "laws" => {
            let Some(page) = data.get(bio) else {
                return Ok(None);
            };
            if page["pagination"]["next"].is_string() {
                return Err("Supply all legislation pages before marking a member checked".into());
            }
            let bills = page["sponsoredLegislation"]
                .as_array()
                .ok_or("Missing sponsoredLegislation array")?;
            let laws = bills.iter().filter_map(law).collect::<Vec<_>>();
            Ok(Some(if laws.is_empty() {
                json!({})
            } else {
                json!({"contributions":laws})
            }))
        }
        _ => Err("Unknown import mode".into()),
    }
}
fn eligibility(mode: &str) -> Result<&'static str> {
    let filter = match mode {
        "salary-current" => {
            r#"p.role IN ('senator','representative') AND p."leftOfficeDate" IS NULL AND p."deathDate" IS NULL AND NOT EXISTS(SELECT FROM "PersonEarning" e WHERE e."personId"=p.id AND e.year=extract(year FROM now() AT TIME ZONE 'UTC') AND e.kind='salary')"#
        }
        "salary-former" => {
            r#"p.role IN ('senator','representative') AND p."leftOfficeDate">='2015-01-03' AND p."deathDate" IS NULL AND NOT EXISTS(SELECT FROM "PersonEarning" e WHERE e."personId"=p.id AND e.kind='salary')"#
        }
        "salary" | "tenure" => {
            r#"p."bioguideId" IS NOT NULL AND p.role IN ('senator','representative')"#
        }
        "education" => r#"p."wikiUrl" LIKE 'https://en.wikipedia.org/wiki/%'"#,
        "education-wiki" => {
            r#"p."educationLevel" IS NULL AND p."wikiUrl" LIKE 'https://en.wikipedia.org/wiki/%'"#
        }
        "laws" => r#"p."bioguideId" IS NOT NULL AND p."utcLawsCheckedDateTime" IS NULL"#,
        "enrich" => r#"p."bioguideId" IS NOT NULL"#,
        _ => return Err("Unsupported mode".into()),
    };
    Ok(filter)
}
async fn save_patch(
    tx: &Transaction<'_>,
    id: i32,
    person: &Value,
    mode: &str,
    data: &Value,
    dry: bool,
) -> Result<bool> {
    let Some(mut body) = patch(mode, data, person)? else {
        return Ok(false);
    };
    body["name"] = person["name"].clone();
    if dry {
        println!("{body}")
    }
    shared::apply(Some(id), tx, &body, dry)
        .await
        .map_err(|e| e.to_string())?;
    if !dry && mode == "laws" {
        tx.execute(
            r#"UPDATE "Person" SET "utcLawsCheckedDateTime"=now() WHERE id=$1"#,
            &[&id],
        )
        .await?;
    }
    Ok(true)
}
async fn process(
    tx: &Transaction<'_>,
    mode: &str,
    data: &Value,
    limit: i64,
    dry: bool,
) -> Result<usize> {
    let mut count = 0;
    if mode == "former" {
        for p in former_profiles(data)? {
            if count >= limit as usize {
                break;
            }
            if tx.query_opt(r#"SELECT 1 FROM "Person" WHERE "wikidataId"=$1 OR "wikiUrl"=$2 OR "bioguideId"=$3 OR name::text=$4 LIMIT 1"#,&[&p["wikidataId"].as_str(),&p["wikiUrl"].as_str(),&p["bioguideId"].as_str().filter(|s|!s.is_empty()),&p["name"].as_str()]).await?.is_some(){continue}
            shared::apply(None, tx, &p, dry)
                .await
                .map_err(|e| e.to_string())?;
            if dry {
                println!("{p}")
            }
            count += 1;
        }
        return Ok(count);
    }
    let filter = eligibility(mode)?;
    let year = Utc::now().year();
    for row in tx.query(&format!(r#"SELECT id,to_jsonb(p) FROM "Person" p WHERE {filter} ORDER BY p.id LIMIT $1 FOR UPDATE"#),&[&limit]).await?{
let id:i32=row.get(0);
let person:Value=row.get(1);
if mode.starts_with("salary"){
let role=person["role"].as_str().ok_or("Missing role")?;
let lines=match mode{
"salary"=>history(data,required(&person,"bioguideId")?,year)?,
"salary-current"=>vec![line(year,role,"",Some("The statutory rate for a Member of Congress (CRS 97-1011)."))],
_=>vec![line(last_year(shared::day(&person["leftOfficeDate"]).ok_or("Bad leave date")?),role,"",Some("The statutory rate for a Member of Congress (CRS 97-1011), the last year in office."))]
};
if lines.is_empty(){continue}
if !dry&&mode=="salary"{tx.execute(r#"DELETE FROM "PersonEarning" WHERE "personId"=$1 AND kind='salary' AND "sourceUrl"=$2"#,&[&id,&CRS]).await?;}
for entry in lines{
let e=shared::earning(&entry).ok_or("Invalid salary row")?;
if dry{println!("{id} {e}")}else{shared::append(tx,id,"PersonEarning",&e).await.map_err(|e|e.to_string())?;}
}
if !dry{rebuild(tx,id).await?;}
}else{
if !save_patch(tx,id,&person,mode,data,dry).await?{continue}
}
count+=1;
}
    Ok(count)
}
pub(super) async fn run(db: &mut Client, f: &Flags) -> Result<()> {
    if f.contains_key("dir") {
        return Err("Use --dir only with standalone --former".into());
    }
    let limit = f
        .get("limit")
        .map(|s| s.parse::<u32>())
        .transpose()?
        .map(i64::from)
        .unwrap_or(i64::MAX);
    let dry = f.contains_key("dry-run");
    let selected = MODES.iter().copied().filter(|mode| f.contains_key(*mode));
    if let Some(path) = f.get("file") {
        let data: Value = serde_json::from_reader(fs::File::open(path)?)?;
        let tx = db.transaction().await?;
        for mode in selected {
            let source = provider::archive(mode, data.get(mode).unwrap_or(&data))?;
            save_mode(&tx, mode, &source, limit, dry).await?;
        }
        if dry {
            tx.rollback().await?
        } else {
            tx.commit().await?
        }
    } else {
        for mode in selected {
            if limit == 0 {
                println!("{mode}: 0 profiles");
                continue;
            }
            if matches!(mode, "laws" | "education-wiki") {
                let count = provider::individual(db, mode, limit, dry).await?;
                println!(
                    "{mode}: {count} profiles {}",
                    if dry { "checked" } else { "saved" }
                );
                continue;
            }
            // Avoid holding locks and transactions over a network call.
            let source = provider::retrieve(db, mode, limit).await?;
            let tx = db.transaction().await?;
            save_mode(&tx, mode, &source, limit, dry).await?;
            if dry {
                tx.rollback().await?
            } else {
                tx.commit().await?
            }
        }
    }
    Ok(())
}
async fn save_mode(
    tx: &Transaction<'_>,
    mode: &str,
    source: &Value,
    limit: i64,
    dry: bool,
) -> Result<()> {
    let count = if mode == "congress" {
        let mut n = 0;
        for row in source["objects"]
            .as_array()
            .ok_or("Missing GovTrack objects")?
            .iter()
            .take(limit as usize)
        {
            if let Some(p) = current(row)? {
                shared::apply(None, tx, &p, dry)
                    .await
                    .map_err(|e| e.to_string())?;
                n += 1;
            }
        }
        n
    } else {
        process(tx, mode, source, limit, dry).await?
    };
    if mode == "congress" {
        println!("{count} congressional profiles processed")
    } else {
        println!(
            "{mode}: {count} profiles {}",
            if dry { "checked" } else { "saved" }
        );
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn representative_pay() {
        let data = json!({"objects":[{"role_type":"representative","person":{"bioguideid":"B"},"startdate":"2023-01-03","enddate":"2025-01-03","leadership_title":"Speaker"}]});
        let salaries = history(&data, "B", 2026).unwrap();
        assert_eq!(salaries.len(), 2);
        assert_eq!(salaries[0]["amount"], 223500);
        assert_eq!(last_year("2025-01-03".parse().unwrap()), 2024);
    }
    #[test]
    fn sourced() {
        let degrees =
            infobox("| education = College ([[B.A.]])<br>University (JD)\n| other = (PhD)");
        assert_eq!(degrees.iter().filter_map(|d| level(d)).max(), Some(4));
        let t = json!({"start":{"value":"2010-01-01"},"end":{"value":"2013-12-31"}});
        let open = json!({"start":{"value":"2015-01-01"}});
        assert_eq!(tenure(&[&open, &t]).unwrap().year(), 2015);
        assert!(law(&json!({"latestAction":{"text":"Introduced"}})).is_none());
    }
}

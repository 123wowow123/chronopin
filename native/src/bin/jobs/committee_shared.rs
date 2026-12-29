use serde_json::{Value, json};
use std::{collections::BTreeMap, env, fs, path::PathBuf};
use tokio_postgres::Client;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
use regex::Regex;
use std::{collections::BTreeSet, time::Duration};
const BASE: &str = "https://unitedstates.github.io/congress-legislators";
const SOURCE: &str =
    "https://unitedstates.github.io/congress-legislators/committee-membership-current.json";
pub(crate) struct Rules {
    sic: Vec<(i32, i32, String)>,
    committees: BTreeMap<String, Vec<String>>,
    sub: Vec<(Regex, Vec<String>)>,
    names: Vec<(Regex, String)>,
    tickers: BTreeMap<String, String>,
}
impl Rules {
    pub(crate) fn new() -> Result<Self> {
        let d: Value = serde_json::from_str(include_str!("conflicts.json"))?;
        let subs: Vec<(String, Vec<String>)> = serde_json::from_value(d["sub"].clone())?;
        let names: Vec<(String, String)> = serde_json::from_value(d["names"].clone())?;
        Ok(Self {
            sic: serde_json::from_value(d["sic"].clone())?,
            committees: serde_json::from_value(d["committees"].clone())?,
            sub: subs
                .into_iter()
                .map(|(re, v)| Ok((Regex::new(&format!("(?i){re}"))?, v)))
                .collect::<Result<_>>()?,
            names: names
                .into_iter()
                .map(|(re, v)| Ok((Regex::new(&format!("(?i){re}"))?, v)))
                .collect::<Result<_>>()?,
            tickers: serde_json::from_str(include_str!("ticker_sectors.json"))?,
        })
    }
    pub(crate) fn industry(&self, sic: i32) -> Option<&str> {
        self.sic
            .iter()
            .filter(|(min, max, _)| (*min..=*max).contains(&sic))
            .min_by_key(|(min, max, _)| max - min > 12)
            .map(|(_, _, s)| s.as_str())
    }
    pub(crate) fn holding(&self, ticker: &str, name: &str) -> Option<&str> {
        self.tickers.get(ticker).map(String::as_str).or_else(|| {
            self.names
                .iter()
                .find(|(rule, _)| rule.is_match(name))
                .map(|(_, s)| s.as_str())
        })
    }
    pub(crate) fn sectors(&self, id: &str, name: &str) -> &[String] {
        if id.len() > 4
            && let Some((_, own)) = self.sub.iter().find(|(rule, _)| rule.is_match(name))
        {
            return own;
        }
        self.committees
            .get(id.get(..4).unwrap_or_default())
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
}
struct Inputs {
    dir: Option<PathBuf>,
    client: reqwest::Client,
}
impl Inputs {
    async fn read(&self, name: &str, url: &str) -> Result<Value> {
        if let Some(dir) = &self.dir {
            return Ok(serde_json::from_reader(fs::File::open(dir.join(name))?)?);
        }
        if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
            return Err("Set --dir to read committee and SEC data offline".into());
        }
        let response = self.client.get(url).send().await?;
        if response.status() == 429 {
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
        Ok(response.error_for_status()?.json().await?)
    }
}
fn required<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("Missing {key}").into())
}
async fn seats(db: &mut Client, rules: &Rules, inputs: &Inputs, dry: bool) -> Result<Value> {
    let committees = inputs
        .read(
            "committees-current.json",
            &format!("{BASE}/committees-current.json"),
        )
        .await?;
    let members = inputs
        .read("committee-membership-current.json", SOURCE)
        .await?;
    let mut info = BTreeMap::new();
    for c in committees.as_array().ok_or("Missing committees")? {
        let id = required(c, "thomas_id")?;
        let name = required(c, "name")?;
        let chamber = required(c, "type")?;
        if !matches!(chamber, "house" | "senate" | "joint") {
            return Err("Invalid chamber".into());
        }
        info.insert(id.to_owned(), (None, name, name, chamber));
        for sub in c["subcommittees"].as_array().into_iter().flatten() {
            info.insert(
                format!("{id}{}", required(sub, "thomas_id")?),
                (Some(id), name, required(sub, "name")?, chamber),
            );
        }
    }
    let tx = db.transaction().await?;
    let people = tx
        .query(
            r#"SELECT "bioguideId",id FROM "Person" WHERE "bioguideId" IS NOT NULL"#,
            &[],
        )
        .await?
        .into_iter()
        .map(|r| (r.get::<_, String>(0).trim().to_string(), r.get::<_, i32>(1)))
        .collect::<BTreeMap<_, _>>();
    let overrides = tx
        .query(
            r#"SELECT "committeeId",sectors FROM "CommitteeSector""#,
            &[],
        )
        .await?
        .into_iter()
        .map(|r| (r.get::<_, String>(0), r.get::<_, Vec<String>>(1)))
        .collect::<BTreeMap<_, _>>();
    let mut rows = vec![];
    let mut unmatched = BTreeSet::new();
    for (id, list) in members.as_object().ok_or("Missing memberships")? {
        let Some(&(parent, group, name, chamber)) = info.get(id) else {
            continue;
        };
        let sectors = overrides
            .get(id)
            .map(Vec::as_slice)
            .unwrap_or_else(|| rules.sectors(id, name));
        for m in list.as_array().ok_or("Invalid seat list")? {
            let Some(person) = people.get(required(m, "bioguide")?) else {
                unmatched.insert(m["name"].as_str().unwrap_or("Unknown"));
                continue;
            };
            rows.push(json!({"personId":person,"committeeId":id,"parentId":parent,"name":if parent.is_some(){format!("{group}: {name}")}else{name.into()},"chamber":chamber,"title":m["title"],"rank":m["rank"],"sectors":sectors,"sourceUrl":SOURCE}));
        }
    }
    if rows.is_empty() {
        return Err("No matching seats, refusing to clear membership".into());
    }
    if !dry {
        tx.batch_execute(r#"DELETE FROM "PersonCommittee""#).await?;
        tx.execute(r#"INSERT INTO "PersonCommittee" ("personId","committeeId","parentId",name,chamber,title,rank,sectors,"sourceUrl")
 SELECT "personId","committeeId","parentId",name,chamber,title,rank,sectors,"sourceUrl" FROM jsonb_populate_recordset(NULL::"PersonCommittee",$1) ON CONFLICT DO NOTHING"#,&[&json!(rows)]).await?;
    }
    tx.commit().await?;
    println!(
        "{} seats, {} unmatched members",
        rows.len(),
        unmatched.len()
    );
    Ok(json!({"seats":rows.len(),"unmatched":unmatched}))
}
async fn names(db: &mut Client, rules: &Rules, dry: bool) -> Result<Value> {
    let tx = db.transaction().await?;
    let rows = tx
        .query(r#"SELECT DISTINCT ticker,asset FROM "PersonTrade""#, &[])
        .await?;
    let mut classified = 0;
    let mut holdings = vec![];
    for row in &rows {
        let ticker: Option<&str> = row.get(0);
        let asset: &str = row.get(1);
        let sector = rules.holding(ticker.unwrap_or_default(), asset);
        if sector.is_some() {
            classified += 1
        }
        holdings.push(json!({"asset":asset,"ticker":ticker,"sector":sector}));
    }
    if !dry {
        tx.execute(r#"UPDATE "PersonTrade" t SET sector=h.sector FROM jsonb_to_recordset($1) AS h(ticker text,asset text,sector text)
 WHERE t.asset=h.asset AND t.ticker IS NOT DISTINCT FROM h.ticker AND t.sector IS DISTINCT FROM h.sector"#,&[&Value::Array(holdings)]).await?;
    }
    tx.commit().await?;
    println!("{classified} of {} holdings classified", rows.len());
    Ok(json!({"classified":classified,"total":rows.len()}))
}
async fn tickers(db: &Client, rules: &Rules, inputs: &Inputs, dry: bool) -> Result<Value> {
    let listing = inputs
        .read(
            "company_tickers.json",
            "https://www.sec.gov/files/company_tickers.json",
        )
        .await?;
    let mut companies = BTreeMap::new();
    for v in listing.as_object().ok_or("Missing SEC listings")?.values() {
        let id = v["cik_str"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .ok_or("Missing CIK")?;
        companies.insert(
            required(v, "ticker")?
                .to_ascii_uppercase()
                .replace('-', "."),
            id,
        );
    }
    if companies.is_empty() {
        return Err("Empty SEC listings".into());
    }
    let rows=db.query(r#"SELECT DISTINCT t.ticker FROM "PersonTrade" t LEFT JOIN "TickerSector" s ON s.ticker=t.ticker WHERE t.ticker IS NOT NULL AND s.ticker IS NULL ORDER BY 1"#,&[]).await?;
    let mut failed = 0;
    for row in &rows {
        let ticker: &str = row.get(0);
        let cik = companies
            .get(&ticker.to_ascii_uppercase().replace('-', "."))
            .copied();
        let mut company = Value::Null;
        if let Some(id) = cik {
            let name = format!("CIK{id:010}.json");
            if inputs.dir.is_none() {
                tokio::time::sleep(Duration::from_millis(130)).await
            }
            match inputs
                .read(&name, &format!("https://data.sec.gov/submissions/{name}"))
                .await
            {
                Ok(v) => company = v,
                Err(e) => {
                    eprintln!("{ticker}: {e}");
                    failed += 1;
                    continue;
                }
            }
        }
        let code = company["sic"]
            .as_str()
            .and_then(|s| s.parse::<i32>().ok())
            .or_else(|| company["sic"].as_i64().and_then(|n| i32::try_from(n).ok()));
        let sector = code.and_then(|c| rules.industry(c));
        if !dry {
            db.execute(r#"INSERT INTO "TickerSector" (ticker,cik,sic,"sicLabel",sector) VALUES($1,$2,$3,$4,$5) ON CONFLICT (ticker) DO NOTHING"#,&[&ticker,&cik,&code,&company["sicDescription"].as_str(),&sector]).await?;
        }
    }
    println!("{} tickers processed", rows.len() - failed);
    if failed > 0 {
        return Err(
            format!("{failed} SEC submissions failed, retry to fill remaining tickers").into(),
        );
    }
    Ok(json!({"processed":rows.len()-failed}))
}
pub(crate) async fn refresh(
    db: &mut Client,
    do_seats: bool,
    do_tickers: bool,
    do_names: bool,
    dry: bool,
    dir: Option<PathBuf>,
) -> Result<Value> {
    let inputs = Inputs {
        dir,
        client: reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent(
                env::var("SEC_USER_AGENT")
                    .unwrap_or_else(|_| "ChronoPin/1.0 (https://www.chronopin.com)".into()),
            )
            .build()?,
    };
    let rules = Rules::new()?;

    let mut result = json!({});
    if do_seats {
        result["seats"] = seats(db, &rules, &inputs, dry).await?;
    }
    if do_tickers {
        result["sectors"] = tickers(db, &rules, &inputs, dry).await?;
    }
    if do_names {
        result["names"] = names(db, &rules, dry).await?;
    }
    Ok(result)
}
#[cfg(test)]
#[test]
fn assignments() {
    let r = Rules::new().unwrap();
    assert_eq!(r.holding("GD", "Example bank"), Some("defense"));
    assert_eq!(r.holding("", "Federal treasury bond"), Some("finance"));
    assert_eq!(r.holding("", "cloud software"), Some("tech"));
    assert_eq!(r.holding("", "Broad Index"), None);
    assert_eq!(r.sectors("HSAS", "Full"), ["defense"]);
    assert_eq!(
        r.sectors("HSAS02", "Energy Programs"),
        ["energy", "utilities"]
    );
    assert_eq!(r.industry(1300), Some("energy"));
}

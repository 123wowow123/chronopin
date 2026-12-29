use super::*;
use std::io::{BufRead, BufReader, Cursor, Read};

fn visit(reader: impl Read, mut row: impl FnMut(&[&str])) -> Result<()> {
    let mut input = BufReader::new(reader.take(1 << 30));
    let mut bytes = vec![];
    loop {
        bytes.clear();
        let n = input.by_ref().take(65537).read_until(b'\n', &mut bytes)?;
        if n == 0 {
            break;
        }
        if n > 65536 {
            return Err("FEC line too long".into());
        }
        let line: String = bytes.iter().map(|&b| char::from(b)).collect();
        let cells = line.trim_end().split('|').collect::<Vec<_>>();
        row(&cells);
    }
    if input.into_inner().limit() == 0 {
        return Err("FEC file too large".into());
    }
    Ok(())
}
async fn bulk(
    dir: Option<&String>,
    year: i32,
    stem: &str,
    file: &str,
    row: impl FnMut(&[&str]),
) -> Result<()> {
    let archive = format!("{stem}{:02}.zip", year % 100);
    if let Some(path) = dir {
        let base = Path::new(path).join(year.to_string());
        if base.join(file).exists() {
            return visit(fs::File::open(base.join(file))?, row);
        }
        let mut zip = zip::ZipArchive::new(fs::File::open(base.join(archive))?)?;
        return visit(zip.by_name(file)?, row);
    }
    if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err("Supply --dir for offline FEC files".into());
    }
    let mut response = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()?
        .get(format!(
            "https://www.fec.gov/files/bulk-downloads/{year}/{archive}"
        ))
        .send()
        .await?
        .error_for_status()?;
    let mut data = vec![];
    while let Some(chunk) = response.chunk().await? {
        if data.len() + chunk.len() > 192 << 20 {
            return Err("FEC archive too large".into());
        }
        data.extend_from_slice(&chunk);
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(data))?;
    visit(zip.by_name(file)?, row)
}
fn candidate(c: &[&str], year: i32) -> Option<Value> {
    if c.len() < 28 || !matches!(c[0].as_bytes(), [b'S' | b'H', b'0'..=b'9', ..]) {
        return None;
    }
    let n = |i: usize| c[i].parse::<f64>().ok().filter(|n| n.is_finite());
    let optional = |i: usize| (!c[i].is_empty()).then_some(c[i]);
    let office = &c[0][..1];
    let date = chrono::NaiveDate::parse_from_str(c[27], "%m/%d/%Y").ok();
    Some(
        json!({"cycle":year,"fecCandidateId":c[0],"office":office,"name":c[1].trim(),"state":c[18],"district":if office=="H"{optional(19)}else{None},"status":optional(2),"party":optional(4),"receipts":n(5),"disbursements":n(7),"cashOnHand":n(10),"individual":n(17),"selfFunded":n(11),"debts":n(16),"coverageEnd":date,"general":!c[23].is_empty(),"votePct":n(24),"pac":n(25),"partyCommittee":n(26),"sourceUrl":format!("https://www.fec.gov/data/candidate/{}/?cycle={year}",c[0])}),
    )
}
fn district(s: &str) -> Option<String> {
    static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(\d+)(?:st|nd|rd|th)\s+(?:congressional\s+)?district").unwrap()
    });
    if ["at large", "at-large", "delegate", "resident commissioner"]
        .iter()
        .any(|k| s.contains(k))
    {
        return Some("00".into());
    }
    Some(format!("{:02}", RE.captures(s)?[1].parse::<u8>().ok()?))
}
fn amount(v: &Value) -> f64 {
    v["receipts"].as_f64().unwrap_or_default()
}
pub(super) async fn build(db: &Client, f: &Flags) -> Result<Vec<Value>> {
    let states: BTreeMap<String, String> = serde_json::from_str(include_str!("states.json"))?;
    let people=db.query(r#"SELECT "bioguideId",name,role,jurisdiction,coalesce(office,'') FROM "Person" WHERE "bioguideId" IS NOT NULL AND (role IN ('representative','senator') OR office ILIKE '%Representative from%' OR office ILIKE '%Senator from%') ORDER BY id"#,&[]).await?;
    let mut grouped: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let dir = f.get("dir");
    let years = f
        .get("cycles")
        .map(String::as_str)
        .unwrap_or("2022,2024,2026")
        .split(',')
        .map(|s| s.trim().parse::<i32>())
        .collect::<std::result::Result<std::collections::BTreeSet<_>, _>>()?;
    for year in years {
        if !(1976..=2100).contains(&year) || year % 2 != 0 {
            return Err("Expected an even FEC year".into());
        }
        let mut all = vec![];
        bulk(
            dir,
            year,
            "weball",
            &format!("weball{:02}.txt", year % 100),
            |c| {
                if let Some(x) = candidate(c, year) {
                    all.push(x)
                }
            },
        )
        .await?;
        if all.is_empty() {
            return Err("No candidates in FEC file".into());
        }
        let mut names = BTreeMap::new();
        bulk(dir, year, "cm", "cm.txt", |c| {
            if c.len() > 1 && !c[1].trim().is_empty() {
                names.insert(c[0].to_owned(), c[1].to_owned());
            }
        })
        .await?;
        let mut gifts: BTreeMap<String, BTreeMap<String, (f64, i64)>> = BTreeMap::new();
        bulk(dir, year, "pas2", "itpas2.txt", |c| {
            if c.len() > 16
                && c[5] == "24K"
                && !c[16].is_empty()
                && let Ok(n) = c[14].parse::<f64>()
                && n.is_finite()
            {
                let g = gifts
                    .entry(c[16].to_owned())
                    .or_default()
                    .entry(c[0].to_owned())
                    .or_default();
                g.0 += n;
                g.1 += 1
            }
        })
        .await?;
        for row in &people {
            let Some(state) = row.get::<_, Option<&str>>(3) else {
                continue;
            };
            let Some((code, _)) = states.iter().find(|(_, v)| v.as_str() == state) else {
                continue;
            };
            let office = row.get::<_, &str>(4).to_lowercase();
            let kind =
                if office.contains("senator") || row.get::<_, Option<&str>>(2) == Some("senator") {
                    "S"
                } else {
                    "H"
                };
            let d = district(&office).filter(|_| kind == "H");
            let same = |r: &&Value| r["state"] == code.as_str() && r["office"] == kind;
            let mut pool = all.iter().filter(same).collect::<Vec<_>>();
            if let Some(d) = d
                && pool.iter().any(|r| r["district"] == d)
            {
                pool.retain(|r| r["district"] == d)
            }
            let Some(me) = pool
                .into_iter()
                .filter(|r| {
                    let n = r["name"].as_str().unwrap_or_default();
                    let (last, first) = n.split_once(',').unwrap_or((n, ""));
                    matches_name(row.get(1), first, last)
                })
                .max_by(|a, b| amount(a).total_cmp(&amount(b)))
            else {
                continue;
            };
            let mut rivals = all
                .iter()
                .filter(same)
                .filter(|r| {
                    r["district"] == me["district"]
                        && r["fecCandidateId"] != me["fecCandidateId"]
                        && (amount(r) > 0. || !r["votePct"].is_null())
                })
                .collect::<Vec<_>>();
            let vote = |v: &Value| v["votePct"].as_f64().unwrap_or(-1.);
            rivals.sort_by(|a, b| {
                vote(b)
                    .total_cmp(&vote(a))
                    .then_with(|| amount(b).total_cmp(&amount(a)))
            });
            rivals.truncate(12);
            let mut pacs = gifts
                .get(me["fecCandidateId"].as_str().unwrap())
                .into_iter()
                .flatten()
                .filter(|(_, g)| g.0 > 0.)
                .collect::<Vec<_>>();
            pacs.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
            let pacs=pacs.into_iter().take(10).map(|(id,(n,count))|json!({"committeeId":id,"name":names.get(id).unwrap_or(id),"count":count,"amount":n.round() as i64,"sourceUrl":format!("https://www.fec.gov/data/committee/{id}/?cycle={year}")})).collect::<Vec<_>>();
            let mut result = me.clone();
            result["rivals"] = json!(rivals);
            result["pacs"] = json!(pacs);
            grouped.entry(row.get(0)).or_default().push(result);
        }
    }
    Ok(grouped
        .into_iter()
        .map(|(bio, cycles)| json!({"bioguideId":bio,"cycles":cycles}))
        .collect())
}
#[test]
fn election_data() {
    let mut c = [""; 28];
    c[0] = "H2TEST";
    c[5] = "7500";
    c[27] = "02/28/2022";
    let v = candidate(&c, 2022).unwrap();
    assert_eq!(v["receipts"], 7500.);
    assert_eq!(v["coverageEnd"], "2022-02-28");
    assert_eq!(
        district("texas's 3rd congressional district").as_deref(),
        Some("03")
    );
    assert_eq!(district("at large").as_deref(), Some("00"));
    let mut found = String::new();
    visit(&b"a|garc\xeda\r\n"[..], |c| found = c[1].to_string()).unwrap();
    assert_eq!(found, "garcía");
}

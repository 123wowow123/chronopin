// Clerk disclosures. Use an archive in offline tests and the same parser for live data.
use super::*;
use chrono::{Datelike, Utc};
use std::io::{Cursor, Read, Write};
#[path = "../../media/remote.rs"]
mod remote;
const CLERK: &str = "https://disclosures-clerk.house.gov/public_disc";
const MAX: usize = 32 * 1024 * 1024;
pub(super) async fn download(source: &str) -> Result<Vec<u8>> {
    let url = address(source).map_err(|_| "Invalid report URL")?;
    let (final_url, data) = remote::bounded(url.clone(), MAX)
        .await
        .map_err(|_| "Disclosure retrieval failed")?;
    if url.origin() != final_url.origin() {
        return Err("Unexpected disclosure redirect".into());
    }
    Ok(data)
}
pub(super) async fn report(dir: Option<&str>, id: &str, url: &str) -> Result<String> {
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    {
        return Err("Invalid disclosure ID".into());
    }
    if let Some(d) = dir {
        let file = Path::new(d).join(format!("{id}.txt"));
        if file.exists() {
            return Ok(fs::read_to_string(file)?);
        }
    }
    let pdf = if let Some(d) = dir {
        fs::read(Path::new(d).join(format!("{id}.pdf")))?
    } else {
        download(url).await?
    };
    if pdf.len() > MAX || !pdf.starts_with(b"%PDF-") {
        return Err("Expected a PDF disclosure".into());
    }
    tokio::task::spawn_blocking(
        move || -> std::result::Result<String, Box<dyn std::error::Error + Send + Sync>> {
            use std::process::{Command, Stdio};
            let mut child = Command::new("pdftotext")
                .args(["-layout", "-", "-"])
                .env_clear()
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| "Install pdftotext for disclosure PDFs")?;
            let mut pipe = child.stdin.take().ok_or("PDF input unavailable")?;
            let feed = std::thread::spawn(move || pipe.write_all(&pdf));
            let mut out = String::new();
            let read = child
                .stdout
                .take()
                .ok_or("PDF output unavailable")?
                .take(MAX as u64 + 1)
                .read_to_string(&mut out);
            let status = child.wait()?;
            feed.join().map_err(|_| "PDF input failed")??;
            if !status.success() || read? > MAX || out.trim().is_empty() {
                return Err("No usable disclosure text".into());
            }
            Ok(out)
        },
    )
    .await?
    .map_err(|e| e.to_string().into())
}
fn xml(raw: Vec<u8>, year: i32) -> Result<String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(raw))?;
    let mut out = String::new();
    if zip
        .by_name(&format!("{year}FD.xml"))?
        .take(128 * 1024 * 1024 + 1)
        .read_to_string(&mut out)?
        > 128 * 1024 * 1024
    {
        return Err("Oversize disclosure index".into());
    }
    Ok(out)
}
fn index(raw: &str) -> Result<Vec<BTreeMap<String, String>>> {
    let entries = regex::Regex::new(r"(?s)<Member>(.*?)</Member>")?;
    let field = regex::Regex::new(r"<(\w+)>([^<]*)</\w+>")?;
    let mut out = vec![];
    if !raw.contains("<Member>") {
        return Err("Invalid House index".into());
    }
    for record in entries.captures_iter(raw) {
        let fields = field
            .captures_iter(&record[1])
            .map(|v| (v[1].to_string(), v[2].trim().to_owned()))
            .collect::<BTreeMap<_, _>>();
        if fields.get("FilingType").is_none_or(|s| s != "P") {
            continue;
        }
        for name in ["DocID", "First", "Last", "StateDst", "FilingDate"] {
            if fields.get(name).is_none_or(|s| s.is_empty()) {
                return Err(format!("Missing {name}").into());
            }
        }
        let id = &fields["DocID"];
        if id.len() > 20 || !id.bytes().all(|c| c.is_ascii_digit()) {
            return Err("Bad document ID".into());
        }
        out.push(fields)
    }
    out.reverse();
    Ok(out)
}
pub(super) async fn build(db: &Client, f: &Flags) -> Result<Vec<Value>> {
    let year = f
        .get("year")
        .map(|s| s.parse())
        .transpose()?
        .unwrap_or_else(|| Utc::now().year());
    if !(2012..=Utc::now().year() + 1).contains(&year) {
        return Err("Bad reporting year".into());
    }
    let limit = f
        .get("limit")
        .map(|s| s.parse())
        .transpose()?
        .unwrap_or(usize::MAX);
    let dir = f.get("fixtures").map(String::as_str);
    let text = if let Some(d) = dir {
        let path = Path::new(d).join(format!("{year}FD"));
        if path.with_extension("xml").exists() {
            fs::read_to_string(path.with_extension("xml"))?
        } else {
            xml(fs::read(path.with_extension("zip"))?, year)?
        }
    } else {
        xml(
            download(&format!("{CLERK}/financial-pdfs/{year}FD.zip")).await?,
            year,
        )?
    };
    let states: BTreeMap<String, String> = serde_json::from_str(include_str!("states.json"))?;
    let people=db.query(r#"SELECT name,"bioguideId",coalesce(jurisdiction,'') FROM "Person" WHERE role='representative' AND "bioguideId" IS NOT NULL"#,&[]).await?;
    let mut rows = vec![];
    for m in index(&text)?.into_iter().take(limit) {
        let id = &m["DocID"];
        let Some(state) = m["StateDst"].get(..2).and_then(|s| states.get(s)) else {
            continue;
        };
        let hits = people
            .iter()
            .filter(|p| {
                let place = p.get::<_, &str>(2);
                (place == state || place.starts_with(&format!("{state}'s ")))
                    && matches_name(p.get(0), &m["First"], &m["Last"])
            })
            .collect::<Vec<_>>();
        let [person] = hits.as_slice() else {
            eprintln!("Unmatched or ambiguous House disclosure {id}");
            continue;
        };
        let bio = person.get::<_, &str>(1);
        if !f.contains_key("replace") && !f.contains_key("prod") && db.query_opt(r#"SELECT 1 FROM "PersonTrade" t JOIN "Person" p ON p.id=t."personId" WHERE chamber='house' AND "filingId"=$1 AND p."bioguideId"=$2 LIMIT 1"#,&[id,&bio]).await?.is_some(){continue;}
        let url = format!("{CLERK}/ptr-pdfs/{year}/{id}.pdf");
        let trades = people_extra::ptr::trades(&report(dir, id, &url).await?)?;
        if trades.is_empty() {
            return Err(format!("No transactions recognized in {id}").into());
        }
        rows.push(json!({"bioguideId":bio,"chamber":"house","filingId":id,"filedDate":day(&m["FilingDate"]).ok_or("Bad filing date")?,"sourceUrl":url,"trades":trades}));
    }
    Ok(rows)
}
#[test]
fn house_index_filters_and_validates() {
    let sample = "<Member><First>Anne</First><Last>Example</Last><StateDst>CA12</StateDst><DocID>123</DocID><FilingDate>3/4/2026</FilingDate><FilingType>P</FilingType></Member>";
    assert_eq!(index(sample).unwrap()[0]["DocID"], "123");
    assert!(index(&sample.replace("123", "../x")).is_err());
    assert!(index(&sample.replace(">P<", ">A<")).unwrap().is_empty());
}

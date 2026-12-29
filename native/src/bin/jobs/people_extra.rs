//! Local imports for reviewed profile, holdings and congressional records.
use super::*;
use std::collections::BTreeSet;
#[path = "people_extra/districts.rs"]
mod districts;
#[path = "people_extra/holdings.rs"]
mod holdings;
#[path = "people_extra/profiles.rs"]
mod profiles;
#[path = "people_extra/ptr.rs"]
pub(crate) mod ptr;
fn get<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("").trim()
}
fn read(p: impl AsRef<Path>) -> Result<Value> {
    Ok(serde_json::from_reader(fs::File::open(p)?)?)
}
fn items<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map(Vec::as_slice).unwrap_or_default()
}
pub(super) async fn run(
    db: Option<&mut Client>,
    root: &Path,
    command: &str,
    args: &[String],
) -> Result<()> {
    let f = match command {
        "people:holdings" => parse(args, &["apply"], &["file", "refresh-dir", "out", "date"])?,
        "people:ptr-probe" => parse(args, &[], &["file", "out"])?,
        "people:districts" => parse(args, &["apply"], &["dir", "date", "out"])?,
        "people:autopilot" | "people:full-profiles" => parse(args, &["apply"], &["file", "out"])?,
        _ => return Err("Unknown people operation".into()),
    };
    if f.contains_key("apply") {
        development()?;
    }
    let output = f.get("out").map(fs::File::create_new).transpose()?;
    let result = match command {
        "people:ptr-probe" => json!(ptr::trades(&fs::read_to_string(
            f.get("file")
                .ok_or("Provide --file with pdftotext layout text")?
        )?)?),
        "people:holdings" if f.contains_key("refresh-dir") => holdings::prepare(root, &f)?,
        _ => {
            let db = db.ok_or("This people job requires DATABASE_URL")?;
            match command {
                "people:districts" => districts::run(db, &f).await?,
                "people:holdings" => holdings::run(db, root, &f).await?,
                _ => profiles::run(db, root, &f, command == "people:full-profiles").await?,
            }
        }
    };
    if let Some(file) = output {
        serde_json::to_writer_pretty(file, &result)?
    } else {
        println!("{}", serde_json::to_string_pretty(&result)?)
    }
    Ok(())
}

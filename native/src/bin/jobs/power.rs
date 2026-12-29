// Local power, campus and construction maintenance. No external credentials.
use super::*;
use chrono::NaiveDate;
use regex::Regex;
use serde_json::Value as V;
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};
use tokio_postgres::Transaction;
#[path = "power/epoch.rs"]
mod epoch;
#[path = "power/facilities.rs"]
mod facilities;
#[path = "power/plans.rs"]
mod plans;
#[path = "power/shapes.rs"]
mod shapes;
#[path = "power/titles.rs"]
mod titles;
#[path = "power/wiki.rs"]
mod wiki;
fn txt<'a>(v: &'a V, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("").trim()
}
fn items(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn number(v: &V) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.trim().replace(',', "").parse().ok())
        .filter(|n| n.is_finite())
}
fn positive(v: &V) -> Option<f64> {
    number(v).filter(|x| *x > 0.)
}
fn ident(v: &V) -> Result<i32> {
    v.as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| *n > 0)
        .ok_or_else(|| "Expected positive integer pin ID".into())
}
fn read(path: &Path) -> Result<V> {
    Ok(serde_json::from_slice(
        &fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?,
    )?)
}
fn ids(raw: Option<&String>) -> Result<Vec<i32>> {
    let Some(s) = raw else { return Ok(vec![]) };
    s.split(',')
        .map(|i| ident(&json!(i.trim().parse::<i32>()?)))
        .collect()
}
fn options(cmd: &str, args: &[String]) -> Result<Flags> {
    let mut rest = args.to_owned();
    let mut keys = vec!["ids", "out"];
    let mut bools = vec!["dry", "dry-run", "apply"];
    if plans::supports(cmd) {
        keys.push("manifest");
        if cmd == "construction:media" {
            keys.push("dir");
        }
        if matches!(
            cmd,
            "construction:status" | "construction:research" | "construction:power"
        ) {
            keys.push("snapshot");
        }
        if matches!(
            cmd,
            "construction:research"
                | "construction:power"
                | "construction:timelines"
                | "construction:dams"
                | "construction:estimates"
        ) {
            keys.push("evidence");
        }
        return parse(&rest, &["dry", "dry-run"], &keys);
    }
    match cmd {
        "power:plant-shapes" => {
            keys.extend(["dir", "tags", "limit"]);
            bools.push("restore");
        }
        "power:site-shapes" => keys.push("dir"),
        "power:wikis" => keys.push("file"),
        "power:epoch" => keys.extend(["dir", "map", "as-of", "author"]),
        "power:campuses" | "power:backfill" | "power:seed" => {
            keys.extend(["dir", "file", "as-of", "author"])
        }
        "power:cooling" | "construction:apply" => {
            if rest.first().is_some_and(|a| !a.starts_with('-')) {
                rest.insert(0, "--file".into())
            }
            keys.extend(["hold", "file"]);
        }
        "construction:titles" | "power:titles" | "power:normalize" | "power:export" => {}
        _ => return Err(format!("Unknown command {cmd}").into()),
    }
    if cmd == "power:seed" {
        keys.retain(|k| *k != "ids");
    }
    let flags = parse(&rest, &bools, &keys)?;
    if flags.contains_key("apply") && (flags.contains_key("dry") || flags.contains_key("dry-run")) {
        return Err("Cannot combine dry run and --apply".into());
    }
    if matches!(cmd, "construction:apply" | "power:cooling") && !flags.contains_key("file") {
        return Err("Pass a reviewed JSON --file".into());
    }
    if cmd == "power:export" && (!flags.contains_key("out") || flags.contains_key("apply")) {
        return Err("power:export requires --out and never applies changes".into());
    }
    Ok(flags)
}
const EXPORT: &str = r#"SELECT jsonb_strip_nulls(jsonb_build_object('id',p.id,'title',p.title,'sourceUrl',p."sourceUrl",'power',to_jsonb(w)-'pinId','energy',(SELECT to_jsonb(e)-'pinId' FROM "PinEnergy" e WHERE e."pinId"=p.id),'datacenter',to_jsonb(d)-'pinId','site-shape',to_jsonb(s)-'pinId','perf',to_jsonb(f)-'pinId','project',to_jsonb(b)-'pinId'))
 FROM "Pin" p LEFT JOIN "PinPower" w ON w."pinId"=p.id LEFT JOIN "PinDatacenter" d ON d."pinId"=p.id LEFT JOIN "PinSiteShape" s ON s."pinId"=p.id LEFT JOIN "PinPerf" f ON f."pinId"=p.id LEFT JOIN "PinProject" b ON b."pinId"=p.id
 WHERE p."utcDeletedDateTime" IS NULL AND (cardinality($1::int[])=0 OR p.id=ANY($1)) AND coalesce(w."pinId",d."pinId",s."pinId",b."pinId") IS NOT NULL ORDER BY p.id"#;
pub(super) fn offline(root: &Path, cmd: &str, args: &[String]) -> Option<Result<()>> {
    plans::supports(cmd).then(|| {
        let flags = options(cmd, args)?;
        let selected = ids(flags.get("ids"))?;

        let data = plans::export(root, cmd, &flags, &selected)?;
        if let Some(out) = flags.get("out") {
            serde_json::to_writer_pretty(
                fs::OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(out)?,
                &data,
            )?;
            eprintln!("{cmd} exported {} proposed rows", data.len());
        } else {
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Ok(())
    })
}
pub(super) async fn run(db: &mut Client, root: &Path, cmd: &str, args: &[String]) -> Result<()> {
    let flags = options(cmd, args)?;
    let selected = ids(flags.get("ids"))?;
    let apply = flags.contains_key("apply");
    if apply {
        development()?;
    }
    let tx = db.transaction().await?;
    let data = execute(&tx, root, cmd, &flags, &selected, apply).await?;
    if let Some(out) = flags.get("out") {
        let file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(out)?;
        serde_json::to_writer_pretty(file, &data)?;
    } else if !apply {
        for record in &data {
            println!("{}", record);
        }
    }
    if apply {
        tx.commit().await?;
    } else {
        tx.rollback().await?;
    }
    println!(
        "{cmd} {} {} rows",
        if apply {
            "applied"
        } else if cmd == "power:export" {
            "exported"
        } else {
            "previewed"
        },
        data.len()
    );
    Ok(())
}
async fn execute(
    tx: &Transaction<'_>,
    root: &Path,
    cmd: &str,
    f: &Flags,
    selected: &[i32],
    apply: bool,
) -> Result<Vec<V>> {
    let dir = f
        .get("dir")
        .map(PathBuf::from)
        .or_else(|| {
            (cmd == "power:epoch")
                .then(|| env::var_os("EPOCH_DIR").map(PathBuf::from))
                .flatten()
        })
        .unwrap_or_else(|| {
            root.join(if cmd == "power:plant-shapes" {
                ".scrape/plant-shapes"
            } else {
                ".scrape/datacenter-stats-2026-10-21"
            })
        });
    match cmd {
        "power:campuses" | "power:backfill" | "power:seed" => {
            facilities::run(tx, root, &dir, cmd, f, selected, apply).await
        }
        "power:wikis" => wiki::run(tx, root, f, selected, apply).await,
        "power:epoch" => epoch::run(tx, &dir, f, selected, apply).await,
        "power:plant-shapes" | "power:site-shapes" => {
            shapes::run(tx, &dir, cmd, f, selected, apply).await
        }
        "power:export" => Ok(tx
            .query(EXPORT, &[&selected])
            .await?
            .into_iter()
            .map(|r| r.get(0))
            .collect()),
        "power:titles"
        | "construction:titles"
        | "construction:apply"
        | "power:normalize"
        | "power:cooling" => titles::plan(tx, cmd, f, selected, apply).await,
        _ => Err(format!("Unsupported command {cmd}").into()),
    }
}
const EPOCH: &str = "https://epoch.ai/data/data-centers";
fn slug(s: &str) -> String {
    s.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}
fn tracker_url(s: &V) -> String {
    format!("https://trackdatacenters.com/usa/{}", slug(txt(s, "state")))
        .trim_end_matches('/')
        .into()
}
fn load_sites(dir: &Path) -> Result<(Vec<V>, Vec<V>)> {
    let path = dir.join("epoch_map_unwrapped.json");
    let tracker = dir.join("trackdatacenters.json");
    if !path.is_file() && !tracker.is_file() {
        return Err("Expected epoch_map_unwrapped.json or trackdatacenters.json in --dir".into());
    }
    Ok((
        if path.is_file() {
            read(&path)?["dataCenters"]
                .as_array()
                .ok_or("Missing dataCenters")?
                .clone()
        } else {
            vec![]
        },
        if tracker.is_file() {
            serde_json::from_slice(&fs::read(tracker)?)?
        } else {
            vec![]
        },
    ))
}
async fn pins(tx: &Transaction<'_>, selected: &[i32], located: bool) -> Result<Vec<V>> {
    Ok(tx.query(r#"SELECT jsonb_build_object('id',p.id,'title',p.title,'sourceUrl',p."sourceUrl",'note',d.note,'lat',ST_Y(p.location::geometry),'lon',ST_X(p.location::geometry),'description',p.description,'summary',p."longFormSummary",'datacenter',to_jsonb(d),'power',to_jsonb(w),'gwh',(SELECT gwh FROM "PinEnergy" WHERE "pinId"=p.id))
 FROM "Pin" p LEFT JOIN "PinDatacenter" d ON d."pinId"=p.id LEFT JOIN "PinPower" w ON w."pinId"=p.id
 WHERE p."utcDeletedDateTime" IS NULL AND (cardinality($1::int[])=0 OR p.id=ANY($1)) AND
 ((d."pinId" IS NOT NULL AND (NOT $2 OR p.location IS NOT NULL)) OR (NOT $2 AND (p.title ~* '(data ?cent(er|re)|AI campus|hyperscale)' OR EXISTS(SELECT FROM "PinTag" WHERE "pinId"=p.id AND lower(name::text) IN ('data centers','ai data centers','data center'))))) ORDER BY p.id"#,&[&selected,&located]).await?.iter().map(|r|r.get(0)).collect())
}
#[cfg(test)]
#[path = "power/fixtures.rs"]
mod fixtures;
fn as_of(f: &Flags) -> Result<NaiveDate> {
    Ok(f.get("as-of")
        .map(String::as_str)
        .unwrap_or("2026-10-31")
        .parse()?)
}
fn author(f: &Flags) -> Result<Option<i32>> {
    f.get("author")
        .map(|n| ident(&json!(n.parse::<i32>()?)))
        .transpose()
}

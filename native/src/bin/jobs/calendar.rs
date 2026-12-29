use super::*;
use chrono::{Datelike, NaiveDate};
use regex::Regex;
use std::{collections::BTreeSet, io::Write, sync::LazyLock, time::Duration};
#[path = "calendar/eclipses.rs"]
mod eclipses;
#[path = "calendar/feeds.rs"]
mod feeds;
#[path = "calendar/icons.rs"]
mod icons;
#[path = "calendar/labels.rs"]
mod labels;
fn save(path: &Path, data: &[u8]) -> Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let temp = dir.join(format!(".calendar-{}.tmp", std::process::id()));
    let mut handle = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)?;
    let result = (|| -> Result<()> {
        handle.write_all(data)?;
        handle.sync_all()?;
        drop(handle);
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
fn save_json(path: &Path, v: &Value) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(v)?;
    bytes.push(b'\n');
    save(path, &bytes)
}
fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_reader(std::io::BufReader::new(
        fs::File::open(path)?,
    ))?)
}
fn offline() -> bool {
    env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1")
}
struct Sources {
    dir: Option<PathBuf>,
    http: reqwest::Client,
}
impl Sources {
    fn new(f: &Flags) -> Result<Self> {
        let dir = f.get("fixtures").map(PathBuf::from);
        if dir.is_none() && offline() {
            return Err("Offline mode requires --fixtures PATH".into());
        }
        Ok(Self {
            dir,
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(40))
                .redirect(reqwest::redirect::Policy::none())
                .user_agent("Chronopin calendar builder (https://chronopin.app)")
                .build()?,
        })
    }
    async fn load(&self, key: &str, url: &str, pause: u64) -> Result<String> {
        if let Some(dir) = &self.dir {
            return Ok(fs::read_to_string(dir.join(key))?);
        }
        for attempt in 1..=4 {
            tokio::time::sleep(Duration::from_millis(pause)).await;
            let r = self.http.get(url).send().await?;
            if attempt < 4 && (r.status().is_server_error() || r.status().as_u16() == 429) {
                tokio::time::sleep(Duration::from_secs(2 * attempt)).await;
                continue;
            }
            if !r.status().is_success() {
                return Err(format!("Source {key} returned {}", r.status()).into());
            }
            return Ok(r.text().await?);
        }
        Err("Source failed".into())
    }
}
pub(super) async fn files(root: &Path, cmd: &str, args: &[String]) -> Result<()> {
    match cmd {
        "favicon:build" => icons::build(root, args),
        "on-this-day:build" | "specialty-days:build" => feeds::build(root, cmd, args).await,
        "specialty-days:translate"
        | "specialty-days:traditions"
        | "specialty-days:traditions-generate" => labels::run(root, cmd, args).await,
        _ => Err(format!("Unknown calendar job {cmd}").into()),
    }
}
pub(super) async fn run(db: &mut Client, _root: &Path, cmd: &str, args: &[String]) -> Result<()> {
    if cmd != "astronomy:eclipses" {
        return Err("Unknown astronomy job".into());
    }
    eclipses::run(db, args).await
}

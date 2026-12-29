use super::*;
#[allow(dead_code)]
#[path = "../../../extra/place_busy.rs"]
mod snapshots;
fn busy(html: &str) -> Option<Value> {
    use std::sync::LazyLock;
    static LIVE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)currently\s+(\d{1,3})\s*%").unwrap());
    static USUAL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)usually\s+(\d{1,3})\s*%").unwrap());
    static HOUR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(\d{1,3})\s*%\s*busy").unwrap());
    static WAIT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:usually\s+(?:a|an)\s+|wait(?:\s+time)?[:\s]+(?:up\s+to\s+)?)(\d{1,3})\s*(?:-|to|–)?\s*(\d{1,3})?\s*min").unwrap()
    });
    let page = Html::parse_document(html);
    let root = page
        .select(&Selector::parse("[role=main]").unwrap())
        .next()
        .unwrap_or(page.root_element());
    let mut live = None;
    let mut typical = None;
    let mut fallback = None;
    for el in root.select(&Selector::parse("[aria-label]").unwrap()) {
        let s = el.attr("aria-label").unwrap_or("");
        let percentage = |re: &Regex| {
            re.captures(s)
                .and_then(|c| c[1].parse::<u8>().ok())
                .filter(|n| *n <= 100)
        };
        live = live.or_else(|| percentage(&LIVE));
        typical = typical.or_else(|| percentage(&USUAL));
        if s.to_ascii_lowercase().contains("current") || s.to_ascii_lowercase().contains("now") {
            fallback = fallback.or_else(|| percentage(&HOUR))
        }
    }
    let typical = typical.or(fallback);
    let text = root
        .text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let wait = WAIT
        .captures(&text)
        .and_then(|c| c.get(2).or_else(|| c.get(1))?.as_str().parse::<u16>().ok());
    let trend = if text.contains("not busy") || text.contains("not too busy") {
        Some("much-less")
    } else if text.contains("less busy than usual") {
        Some("less")
    } else if text.contains("as busy as it gets") || text.contains("very busy") {
        Some("much-more")
    } else if text.contains("busier than usual") {
        Some("more")
    } else if text.contains("as busy as usual") || text.contains("usually") && text.contains("busy")
    {
        Some("usual")
    } else {
        None
    };
    (live.is_some() || typical.is_some() || wait.is_some() || trend.is_some())
        .then(|| json!({"live":live,"typical":typical,"waitMinutes":wait,"trend":trend}))
}
pub(super) fn publish(place: &str, html: &str) -> Result<()> {
    let Some(dir) = env::var_os("CHRONOPIN_PLACE_CACHE").filter(|d| !d.is_empty()) else {
        return Ok(());
    };
    let Some(value) = busy(html) else {
        return Ok(());
    };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir)?;
    let target = snapshots::path(dir, place);
    let temp = target.with_extension(format!("{}.tmp", std::process::id()));
    let mut f = fs::File::create_new(&temp)?;
    serde_json::to_writer(
        &mut f,
        &json!({"place":place,"observedAt":chrono::Utc::now(),"busy":value}),
    )?;
    drop(f);
    fs::rename(temp, target)?;
    Ok(())
}
#[test]
fn labels_and_wait() {
    let v=busy(r#"<div role="main"><span aria-label="Currently 45% busy, usually 70% busy"></span>Wait time: 20–45 min. Less busy than usual.</div>"#).unwrap();
    assert_eq!(
        v,
        json!({"live":45,"typical":70,"waitMinutes":45,"trend":"less"})
    );
    assert!(busy("No readings available").is_none());
    assert_eq!(
        busy("<div aria-label='Current hour: 64% busy'></div>").unwrap()["typical"],
        64
    );
}

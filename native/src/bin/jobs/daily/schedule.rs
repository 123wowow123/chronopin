use super::*;
use chrono::{DateTime, Datelike, Duration, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
fn due(job: &Value, now: DateTime<Utc>) -> Result<Option<(DateTime<Utc>, String)>> {
    if job["enabled"] != true {
        return Ok(None);
    }
    let zone = tools::string(job, "timeZone")?.parse::<Tz>()?;
    let day = now.with_timezone(&zone).date_naive();
    let week = job["dayOfWeek"].as_u64();
    let month = job["dayOfMonth"].as_u64();
    if week.is_some_and(|w| w > 6)
        || month.is_some_and(|m| !(1..=31).contains(&m))
        || week.is_some() && month.is_some()
    {
        return Err("Invalid job day".into());
    }
    let grace = Duration::hours(if week.is_some() || month.is_some() {
        24
    } else {
        2
    });
    let mut slots = vec![];
    for date in [day - Duration::days(1), day] {
        if week.is_some_and(|w| date.weekday().num_days_from_sunday() as u64 != w)
            || month.is_some_and(|m| date.day() as u64 != m)
        {
            continue;
        }
        for t in job["times"].as_array().ok_or("Missing times")? {
            let time = NaiveTime::parse_from_str(t.as_str().ok_or("Invalid time")?, "%H:%M")?;
            let local = date.and_time(time);
            // A missing clock hour moves forward with the DST jump. A repeated hour has one slot.
            let Some(at) = zone.from_local_datetime(&local).earliest().or_else(|| {
                zone.from_local_datetime(&(local + Duration::hours(1)))
                    .earliest()
            }) else {
                continue;
            };
            let at = at.with_timezone(&Utc);
            if at <= now && now - at <= grace {
                slots.push((
                    at,
                    format!(
                        "{}@{date}T{} {zone}",
                        tools::string(job, "id")?,
                        time.format("%H:%M")
                    ),
                ));
            }
        }
    }
    Ok(slots.into_iter().max_by_key(|s| s.0))
}
pub(super) async fn tick(db: &mut Client, root: &Path, args: &[String]) -> Result<()> {
    let f = parse(args, &["dry-run"], &["at", "driver"])?;
    let dry = f.contains_key("dry-run");
    if !dry && f.contains_key("at") {
        return Err("--at requires --dry-run".into());
    }
    validate_mode(
        &f,
        !dry && env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1"),
    )?;
    let now = match f.get("at") {
        Some(s) => s.parse::<DateTime<Utc>>()?,
        None => Utc::now(),
    };
    let mut ready = vec![];
    for job in load(db, None).await? {
        if let Some((at, key)) = due(&job, now)? {
            let taken = db
                .query_opt(
                    r#"SELECT id FROM "JobRun" WHERE "jobId"=$1 AND slot=$2"#,
                    &[&tools::string(&job, "id")?, &key],
                )
                .await?;
            if taken.is_none() {
                ready.push((at, job, key));
            }
        }
    }
    ready.sort_by_key(|r| r.0);
    if dry {
        println!(
            "{}",
            json!({"due":ready.iter().map(|(at,_,key)|json!({"slot":key,"at":at})).collect::<Vec<_>>()})
        );
        return Ok(());
    }
    execute(
        db,
        root,
        &f,
        ready.into_iter().map(|(_, job, key)| (job, key)).collect(),
    )
    .await
}
#[cfg(test)]
mod tests {
    use super::*;
    fn slot(job: &Value, when: &str) -> Option<String> {
        due(job, when.parse().unwrap()).unwrap().map(|p| p.1)
    }
    #[test]
    fn windows() {
        let mut j = json!({"id":"weekly","enabled":true,"times":["22:45","02:30"],"timeZone":"America/Los_Angeles"});
        assert_eq!(
            slot(&j, "2026-12-29T08:20:00Z").as_deref(),
            Some("weekly@2026-12-28T22:45 America/Los_Angeles")
        );
        assert!(slot(&j, "2026-12-29T09:00:00Z").is_none());
        j["dayOfWeek"] = json!(1);
        assert!(slot(&j, "2026-12-29T09:00:00Z").is_some());
        assert!(slot(&j, "2026-12-30T09:00:00Z").is_none());
        j["dayOfWeek"] = Value::Null;
        j["dayOfMonth"] = json!(28);
        assert!(slot(&j, "2026-12-29T09:00:00Z").is_some());
        j["enabled"] = json!(false);
        assert!(slot(&j, "2026-12-29T09:00:00Z").is_none());
    }
    #[test]
    fn clock_changes() {
        let mut j =
            json!({"id":"x","enabled":true,"times":["02:30"],"timeZone":"America/Los_Angeles"});
        assert!(slot(&j, "2026-03-08T10:40:00Z").is_some());
        j["times"] = json!(["01:30"]);
        let a = slot(&j, "2026-11-01T08:40:00Z");
        assert!(a.is_some());
        assert_eq!(a, slot(&j, "2026-11-01T09:40:00Z"));
    }
}

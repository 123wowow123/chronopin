use super::*;
const IGNORE: &str = "open opens opened opening fully officially launch launches launched release releases released premiere premieres premiered debut debuts inaugurated inauguration inaugurates begins begin starts start arrives arrive marks unveils unveiled announced announces completes completed completion goes live set new first as in on of to at by its the and for with a an";
fn anchors(title: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    title
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| {
            !w.is_empty()
                && !IGNORE.split_whitespace().any(|s| s == *w)
                && seen.insert(w.to_string())
        })
        .map(str::to_owned)
        .collect()
}
fn overlap(words: &[String], text: &str) -> usize {
    let text = text.to_lowercase();
    let terms = text
        .split(|c: char| !c.is_alphanumeric())
        .collect::<HashSet<_>>();
    words.iter().filter(|s| terms.contains(s.as_str())).count() * 100 / words.len().max(1)
}
fn evidence(date: NaiveDate, words: &[String], body: &str) -> Option<String> {
    let patterns = ["%Y-%m-%d", "%B %-d, %Y", "%-d %B %Y", "%b %-d, %Y"]
        .map(|f| date.format(f).to_string().to_lowercase());
    let tokens = body.split_whitespace().collect::<Vec<_>>();
    for slice in tokens.windows(tokens.len().clamp(1, 40)) {
        let text = slice.join(" ");
        if patterns.iter().any(|s| text.to_lowercase().contains(s)) && overlap(words, &text) >= 80 {
            return Some(text);
        }
    }
    None
}
fn known(row: &tokio_postgres::Row) -> Job<HashSet<String>> {
    Ok(row
        .try_get::<_, Option<String>>(3)?
        .into_iter()
        .chain(row.try_get::<_, Vec<String>>(4)?)
        .filter_map(|s| wiki_key(&s))
        .collect())
}
const PIN_SQL: &str = r#"SELECT p.title,p."utcStartDateTime"::date,coalesce(p."utcEndDateTime",p."utcStartDateTime")::date,p."sourceUrl",ARRAY(SELECT r.url::text FROM "PinReference" r WHERE r."pinId"=p.id) FROM "Pin" p WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL"#;
async fn check_pin(db: &mut Client, id: i32, dry: bool, model: Option<&Provider>) -> Job<usize> {
    let Some(pin) = db.query_opt(PIN_SQL, &[&id]).await? else {
        return Ok(0);
    };
    let title: &str = pin.try_get(0)?;
    let date: NaiveDate = pin.try_get(1)?;
    let end: NaiveDate = pin.try_get(2)?;
    let words = anchors(title);
    if words.is_empty() || date < NaiveDate::from_ymd_opt(2005, 1, 1).unwrap() {
        return Ok(0);
    }
    let mut urls = known(&pin)?;
    let mut names = HashSet::new();
    let mut queries = HashSet::new();
    let mut candidates = vec![];
    for count in [words.len(), 3, 2] {
        let term = words
            .iter()
            .take(count)
            .cloned()
            .collect::<Vec<_>>()
            .join(" ");
        if !queries.insert(term.clone()) {
            continue;
        }
        let query = Url::parse_with_params(
            "https://itunes.apple.com/search",
            &[
                ("term", term.as_str()),
                ("entity", "podcastEpisode"),
                ("country", "us"),
                ("limit", "25"),
            ],
        )?;
        let Some(data) = external::json(query.as_str(), 600).await else {
            continue;
        };
        for item in array(&data["results"]) {
            let Some(key) = wiki_key(txt(item, "trackViewUrl")) else {
                continue;
            };
            let Some(day) = txt(item, "releaseDate")
                .get(..10)
                .and_then(|s| s.parse::<NaiveDate>().ok())
            else {
                continue;
            };
            let distance = (day - date).num_days();
            let score = overlap(
                &words,
                &format!("{} {}", txt(item, "trackName"), txt(item, "description")),
            );
            if score < 60
                || distance < -365
                || (day - end).num_days() > 60
                || !urls.insert(key)
                || !names.insert((txt(item, "trackName").to_owned(), day))
            {
                continue;
            }
            candidates.push((score, distance.abs(), day, item.clone()));
        }
        if online() {
            tokio::time::sleep(Duration::from_millis(3500)).await
        }
        if candidates.len() >= 4 {
            break;
        }
    }
    candidates.sort_by_key(|r| (std::cmp::Reverse(r.0), r.1));
    let mut accepted = vec![];
    for (_, _, day, episode) in candidates.into_iter().take(4) {
        let url = txt(&episode, "trackViewUrl");
        let label = format!(
            "{}: {}",
            txt(&episode, "collectionName"),
            txt(&episode, "trackName")
        );
        let transcript = transcript::episode(url, None).await.unwrap_or_default();
        let notes = txt(&episode, "description")
            .chars()
            .take(3000)
            .collect::<String>();
        let text = txt(&transcript, "text");
        let tokens = text.split_whitespace().collect::<Vec<_>>();
        let passages = tokens
            .chunks(120)
            .map(|s| s.join(" "))
            .filter(|s| overlap(&words, s) >= 60)
            .take(3)
            .collect::<Vec<_>>();
        let verdict = if let Some(model) = model {
            model.generate("Check whether the episode specifically supports this event and date, using the provided evidence only. Return sameEvent boolean, confidence integer 0..100 and reasoning.",json!({"event":title,"date":date,"end":end,"episode":label,"notes":notes,"published":day,"passages":passages})).await
        } else {
            None
        };
        let decision = if let Some(v) = verdict {
            v["confidence"]
                .as_i64()
                .filter(|n| v["sameEvent"] == true && (70..=100).contains(n))
                .map(|n| (n as i16, txt(&v, "reasoning").to_owned()))
        } else {
            evidence(date, &words, &notes)
                .or_else(|| evidence(date, &words, text))
                .map(|s| (70, format!("{label} ({day}) says: {s}")))
        };
        println!(
            "pin {id}: {label} ({day}), confidence {:?}",
            decision.as_ref().map(|p| p.0)
        );
        if let Some((score, why)) = decision
            && url.len() <= 4000
            && !why.is_empty()
        {
            accepted.push((
                score,
                url.to_owned(),
                label.chars().take(1024).collect::<String>(),
                day,
                why.chars().take(2000).collect::<String>(),
            ))
        }
    }
    if dry || accepted.is_empty() {
        return Ok(0);
    }
    accepted.sort_by_key(|r| std::cmp::Reverse(r.0));
    let tx = db.transaction().await?;
    let Some(fresh) = tx
        .query_opt(&format!("{PIN_SQL} FOR UPDATE OF p"), &[&id])
        .await?
    else {
        return Ok(0);
    };
    if fresh.get::<_, &str>(0) != title
        || fresh.get::<_, NaiveDate>(1) != date
        || fresh.get::<_, NaiveDate>(2) != end
    {
        return Ok(0);
    }
    let mut existing = known(&fresh)?;
    let mut added = 0;
    for (score, url, label, day, why) in accepted.into_iter().take(2) {
        if !existing.insert(wiki_key(&url).ok_or("Bad URL")?) {
            continue;
        }
        tx.execute(r#"INSERT INTO "PinReference"("pinId",url,title,confidence,"publishedDate",reasoning) VALUES($1,$2,$3,$4,$5,$6)"#,&[&id,&url,&label,&score,&day,&why]).await?;
        added += 1;
    }
    if added > 0 {
        as_job(sync_tx(&tx, id).await)?
    }
    tx.commit().await?;
    Ok(added)
}
pub(super) async fn check(db: &mut Client, args: &[String]) -> Job<()> {
    let opts = parse(args, &["dry-run"], &["id", "since"])?;
    let ids=match(opts.get("id"),opts.get("since")){
 (Some(id),None)=>vec![id.parse::<i32>()?],
 (None,Some(day))=>db.query(r#"SELECT id FROM "Pin" WHERE "utcDeletedDateTime" IS NULL AND "utcCreatedDateTime">=$1::date ORDER BY id"#,&[&day.parse::<NaiveDate>()?]).await?.iter().map(|r|r.get(0)).collect(),
 _=>return Err("Specify one of --id or --since".into())
 };
    let mut added = 0;
    let provider = Provider::new();
    for id in &ids {
        added += check_pin(db, *id, opts.contains_key("dry-run"), provider.as_ref()).await?
    }
    println!("{} pins checked, {added} references added", ids.len());
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keyword_check_requires_an_exact_date() {
        let words = anchors("The Mercury Orbit opens");
        let date = "2026-12-03".parse().unwrap();
        assert_eq!(words, ["mercury", "orbit"]);
        assert!(evidence(date, &words, "Mercury Orbit opens December 3, 2026.").is_some());
        assert!(evidence(date, &words, "Mercury Orbit opens December 4, 2026.").is_none())
    }
}

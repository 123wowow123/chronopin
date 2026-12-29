use super::*;
use futures_util::{StreamExt, stream};
use std::{sync::LazyLock, time::Duration};
const CLAIM: &str = concat!(
    "WITH eligible AS (",
    include_str!("eligible.sql"),
    include_str!("claim.sql")
);
static MESSAGES: LazyLock<V> =
    LazyLock::new(|| serde_json::from_str(include_str!("reminders.json")).unwrap());
fn messages(locale: &str) -> &'static V {
    MESSAGES.get(locale).unwrap_or(&MESSAGES["en"])
}
fn reminder(locale: &str, kind: &str, minutes: i32) -> String {
    let m = messages(locale);
    if kind == "start" {
        return m["start"].as_str().unwrap().into();
    }
    let n = minutes.clamp(1, 15);
    let plural = match (locale, n) {
        (_, 1) => "one",
        ("ar", 2) => "two",
        ("ar", 3..=10) | ("ru", 2..=4) => "few",
        ("ar" | "ru", _) => "many",
        _ => "other",
    };
    m["soon"]
        .as_str()
        .or_else(|| m[plural].as_str())
        .unwrap()
        .replace("{count}", &n.to_string())
}
fn evaluate(kind: &str, label: &str, threshold: f64, base: &V, now: &V) -> Option<(V, Option<V>)> {
    let mut next = base.as_object().cloned().unwrap_or_default();
    let mut best = None;
    let mut largest = threshold;
    for (key, value) in now.as_object()? {
        let Some(to) = value.as_f64() else { continue };
        let Some(from) = base.get(key).and_then(V::as_f64) else {
            next.insert(key.clone(), value.clone());
            continue;
        };
        let market = kind == "market";
        let size = if market {
            (to - from).abs()
        } else if from > 0. {
            ((to - from) / from).abs() * 100.
        } else {
            0.
        };
        if size > largest {
            largest = size;
            best = Some(
                json!({"kind":kind,"label":label,"outcome":market.then_some(key),"from":from,"to":to,"unit":if market{"points"}else{"percent"}}),
            );
        }
    }
    if best.is_some() {
        return Some((now.clone(), best));
    }
    let next = V::Object(next);
    (next != *base).then_some((next, None))
}
fn move_body(locale: &str, m: &V) -> String {
    let from = m["from"].as_f64().unwrap();
    let to = m["to"].as_f64().unwrap();
    let fmt = |n: f64| {
        if m["kind"] == "market" {
            format!("{}%", n.round())
        } else {
            format!("${n:.2}")
        }
    };
    let label = m["label"].as_str().unwrap();
    let subject = if let Some(outcome) = m["outcome"].as_str() {
        format!("{outcome} · {label}")
    } else {
        label.into()
    };
    messages(locale)[if to > from { "rose" } else { "fell" }]
        .as_str()
        .unwrap()
        .replace("{from}", &fmt(from))
        .replace("{to}", &fmt(to))
        .replace("{label}", &subject)
}
type Notice = (i32, V);
fn notice(
    user: i32,
    pin: Option<i32>,
    kind: &str,
    title: &str,
    body: String,
    tag: String,
) -> Notice {
    let url = pin
        .map(|id| crate::pages::pin_path(id, title))
        .unwrap_or_else(|| "/".into());
    (
        user,
        json!({"pinId":pin.unwrap_or_default(),"type":kind,"title":title,"url":url,"body":body,"tag":tag,"image":null}),
    )
}
async fn deliver(app: &App, notices: Vec<Notice>) {
    for (uid, payload) in &notices {
        live::alert(&[*uid], payload);
    }
    stream::iter(notices)
        .for_each_concurrent(4, |(uid, payload)| async move {
            crate::admin::push::send(app, &[uid], &payload).await;
        })
        .await;
}
async fn due(app: &App) -> Result<()> {
    let db = app.pool.get().await.map_err(db_error)?;
    let rows = db
        .query(include_str!("reminders.sql"), &[])
        .await
        .map_err(db_error)?;
    drop(db);
    let notices = rows
        .iter()
        .map(|r| {
            let kind: &str = r.get(2);
            let id: i32 = r.get(3);
            let body = reminder(r.get::<_, Option<&str>>(1).unwrap_or("en"), kind, r.get(5));
            notice(
                r.get(0),
                Some(id),
                kind,
                r.get(4),
                body,
                format!("pin-{id}-{kind}"),
            )
        })
        .collect();
    deliver(app, notices).await;
    Ok(())
}
async fn current(kind: &str, subject: &str, reference: Option<&V>) -> Option<V> {
    match kind {
        "stock" => {
            let sym = stocks::normalize(subject)?;
            if sym != subject {
                return None;
            }
            let (_, q) = stocks::identify(&sym).await?;
            Some(json!({"price":q["price"].as_f64()?}))
        }
        "market" => {
            let m = markets::parse(reference?["url"].as_str()?)?;
            if m.alert_key() != subject {
                return None;
            }
            alerts::chances(&markets::odds(m).await.ok()??).ok()
        }
        _ => None,
    }
}
async fn update(app: &App, r: &tokio_postgres::Row, now: &V) -> Result<Option<Notice>> {
    let id: i32 = r.get(0);
    let label: &str = r.get(4);
    let base: Option<V> = r.get(7);
    let Some((next, movement)) = evaluate(
        r.get(2),
        label,
        r.get(6),
        base.as_ref().unwrap_or(&V::Null),
        now,
    ) else {
        return Ok(None);
    };
    let db = app.pool.get().await.map_err(db_error)?;
    let won = db
        .query_opt(CLAIM, &[&id, &r.get::<_, &str>(9), &base, &next, &movement])
        .await
        .map_err(db_error)?;
    let (Some(won), Some(m)) = (won, movement) else {
        return Ok(None);
    };
    let title = r.get::<_, Option<&str>>(11).unwrap_or(label);
    let body = move_body(r.get::<_, Option<&str>>(10).unwrap_or("en"), &m);
    Ok(Some(notice(
        won.get(0),
        r.get(5),
        "move",
        title,
        body,
        format!("move-{id}"),
    )))
}
async fn moves(app: &App) -> Result<()> {
    let db = app.pool.get().await.map_err(db_error)?;
    let rows = db
        .query(include_str!("eligible.sql"), &[])
        .await
        .map_err(db_error)?;
    drop(db);
    let mut groups = HashMap::<(String, String), Vec<_>>::new();
    for row in rows {
        groups
            .entry((row.get(2), row.get(3)))
            .or_default()
            .push(row);
    }
    stream::iter(groups)
        .for_each_concurrent(4, |((kind, subject), rows)| async move {
            let reference = rows[0].get::<_, Option<V>>(8);
            let Some(now) = current(&kind, &subject, reference.as_ref()).await else {
                return;
            };
            let mut notices = vec![];
            for r in &rows {
                if let Ok(Some(notice)) = update(app, r, &now).await {
                    notices.push(notice)
                }
            }
            deliver(app, notices).await;
        })
        .await;
    Ok(())
}
async fn searches(app: &App) -> Result<()> {
    let db = app.pool.get().await.map_err(db_error)?;
    let rows = db
        .query(
            r#"SELECT s.id,s."userId",s.query,s."utcLastCheckedDateTime",now(),s.xmin::text
 FROM "SearchAlert" s JOIN "User" u ON u.id=s."userId" AND u."utcDeletedDateTime" IS NULL
 WHERE s."utcDeletedDateTime" IS NULL AND (s."notifyBell" OR s."notifyDigest")
 ORDER BY s."utcLastCheckedDateTime",s.id LIMIT 60"#,
            &[],
        )
        .await
        .map_err(db_error)?;
    drop(db);
    stream::iter(rows)
        .for_each_concurrent(3, |row| async move {
            let (id, user, query, since, until, revision): (
                i32,
                i32,
                &str,
                DateTime<Utc>,
                DateTime<Utc>,
                &str,
            ) = (
                row.get(0),
                row.get(1),
                row.get(2),
                row.get(3),
                row.get(4),
                row.get(5),
            );
            let Ok(ids) = crate::pages::alert_ids(app, query, user, since, until).await else {
                eprintln!("Search alert {id} match failed");
                return;
            };
            let Ok(db) = app.pool.get().await else { return };
            if let Err(error) = db
                .execute(
                    include_str!("search-sweep.sql"),
                    &[&id, &since, &until, &revision, &ids],
                )
                .await
            {
                db_error(error);
            }
        })
        .await;
    Ok(())
}
fn ticker(locale: &str, data: &V) -> V {
    let symbol = data["symbol"].as_str().unwrap_or("");
    let day = data["day"].as_str().unwrap_or("");
    let change = data["change"].as_f64().unwrap_or_default();
    let multiple = data["multiple"].as_f64().unwrap_or_default();
    let decimal = |s: String| {
        if matches!(
            locale,
            "es" | "fr" | "de" | "it" | "pt" | "ru" | "id" | "vi"
        ) {
            s.replace('.', ",")
        } else {
            s
        }
    };
    let pct = format!("{:.1}", change.abs() * 100.);
    let body = messages(locale)[if change > 0. {
        "tickerUp"
    } else {
        "tickerDown"
    }]
    .as_str()
    .unwrap()
    .replace(
        "{change}",
        &format!("{}%", decimal(pct.trim_end_matches(".0").into())),
    )
    .replace("{multiple}", &decimal(format!("{multiple:.1}")))
    .replace("{day}", day)
    .replace("{symbol}", symbol);
    json!({"pinId":0,"type":"ticker","title":symbol,"body":body,"url":"/trades","tag":format!("ticker-{symbol}-{day}"),"image":null})
}
pub(crate) async fn notify_tickers(app: &App, users: Vec<tokio_postgres::Row>, data: &V) {
    let notices = users
        .iter()
        .map(|r| {
            (
                r.get(0),
                ticker(r.get::<_, Option<&str>>(1).unwrap_or("en"), data),
            )
        })
        .collect();
    deliver(app, notices).await;
}
fn enabled(setting: Option<&str>, offline: Option<&str>) -> bool {
    setting == Some("1") && matches!(offline, None | Some("0"))
}
pub(crate) fn start_alerts(app: App) {
    if cfg!(test)
        || !enabled(
            std::env::var("CHRONOPIN_ALERT_WORKER").ok().as_deref(),
            std::env::var("CHRONOPIN_OFFLINE").ok().as_deref(),
        )
    {
        return;
    }
    for seconds in [20, 60, 300] {
        let app = app.clone();
        tokio::spawn(async move {
            let mut timer = tokio::time::interval(Duration::from_secs(seconds));
            timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                timer.tick().await;
                let result = if seconds == 20 {
                    due(&app).await
                } else if seconds == 60 {
                    moves(&app).await
                } else {
                    searches(&app).await
                };
                if let Err(status) = result {
                    eprintln!("Alert worker failed with {status}");
                }
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_opt_in() {
        assert!(!enabled(None, None));
        assert!(!enabled(Some("true"), None));
        assert!(!enabled(Some("1"), Some("1")));
        assert!(enabled(Some("1"), None))
    }
    #[test]
    fn measure_and_rebase() {
        let base = json!({"price":200.});
        assert!(evaluate("stock", "Company", 5., &base, &json!({"price":210.})).is_none());
        let (next, m) = evaluate("stock", "Company", 5., &base, &json!({"price":189.})).unwrap();
        assert_eq!(next["price"], 189.);
        assert_eq!(
            move_body("en", &m.unwrap()),
            "Company fell from $200.00 to $189.00"
        );
        let (first, change) =
            evaluate("market", "Election", 5., &V::Null, &json!({"One":40})).unwrap();
        assert!(change.is_none());
        let (new, change) = evaluate(
            "market",
            "Election",
            5.,
            &first,
            &json!({"One":44,"Two":61}),
        )
        .unwrap();
        assert_eq!(new, json!({"One":40,"Two":61}));
        assert!(change.is_none());
        let (_, m) = evaluate("market", "Election", 5., &new, &json!({"One":46,"Two":50})).unwrap();
        assert_eq!(
            move_body("en", &m.unwrap()),
            "Two · Election fell from 61% to 50%"
        );
    }
    #[test]
    fn translated_notices() {
        let fixture = json!({"symbol":"TEST","day":"2026-04-03","change":0.125,"multiple":2.75});
        assert_eq!(ticker("en", &fixture)["tag"], "ticker-TEST-2026-04-03");
        assert!(
            ticker("es", &fixture)["body"]
                .as_str()
                .unwrap()
                .contains("12,5%")
        );
        assert_eq!(
            reminder("en", "soon", 20),
            "Starts in 15 minutes · a pin you watch"
        );
        assert!(reminder("ru", "soon", 4).contains("4 минуты"));
        assert!(reminder("ar", "soon", 2).contains("دقيقتين"));
        for lang in MESSAGES.as_object().unwrap().keys() {
            for n in 1..=15 {
                assert!(!reminder(lang, "soon", n).contains("{count}"));
            }
            assert!(!reminder(lang, "start", 0).is_empty());
        }
    }
}

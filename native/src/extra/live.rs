use super::*;
use axum::{
    response::sse::{Event, Sse},
    routing::put,
};
use futures_util::{StreamExt, stream};
use std::{
    convert::Infallible,
    sync::{LazyLock, Mutex, OnceLock},
    time::Duration,
};
use tokio::{
    sync::{broadcast, mpsc, watch},
    task::JoinHandle,
    time::MissedTickBehavior,
};

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/live", get(open))
        .route("/api/live/{id}/stocks", put(stocks))
        .route("/api/live/{id}/odds", put(odds))
}

#[derive(Clone, Default)]
struct Subscriptions {
    stocks: Vec<i32>,
    odds: Vec<i32>,
}
static CONNECTIONS: LazyLock<Mutex<HashMap<String, watch::Sender<Subscriptions>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

struct StreamState {
    id: String,
    rx: mpsc::Receiver<Event>,
    jobs: Vec<JoinHandle<()>>,
}
impl Drop for StreamState {
    fn drop(&mut self) {
        if let Ok(mut all) = CONNECTIONS.lock() {
            all.remove(&self.id);
        }
        for job in &self.jobs {
            job.abort()
        }
    }
}
fn ids(input: &V) -> Result<Vec<i32>> {
    let mut seen = HashSet::new();
    Ok(input["pins"]
        .as_array()
        .ok_or(BAD)?
        .iter()
        .filter_map(|n| {
            n.as_i64()
                .and_then(|i| i.try_into().ok())
                .or_else(|| n.as_str()?.parse().ok())
        })
        .filter(|&id| id > 0 && seen.insert(id))
        .take(40)
        .collect())
}
fn subscribe(app: &App, h: &HeaderMap, id: &str, body: V, stocks: bool) -> Result<S> {
    if !auth::same_origin(app, h) {
        return Err(S::FORBIDDEN);
    }
    let wanted = ids(&body)?;
    let all = CONNECTIONS.lock().map_err(|_| S::SERVICE_UNAVAILABLE)?;
    let channel = all.get(id).ok_or(MISSING)?;
    channel.send_modify(|sub| {
        if stocks {
            sub.stocks = wanted
        } else {
            sub.odds = wanted
        }
    });
    Ok(S::NO_CONTENT)
}
async fn stocks(
    State(app): State<App>,
    Path(id): Path<String>,
    h: HeaderMap,
    Json(body): Json<V>,
) -> Result<S> {
    subscribe(&app, &h, &id, body, true)
}
async fn odds(
    State(app): State<App>,
    Path(id): Path<String>,
    h: HeaderMap,
    Json(body): Json<V>,
) -> Result<S> {
    subscribe(&app, &h, &id, body, false)
}
fn timer(seconds: u64) -> tokio::time::Interval {
    let mut i = tokio::time::interval(Duration::from_secs(seconds));
    i.set_missed_tick_behavior(MissedTickBehavior::Skip);
    i
}
fn event(kind: &str, body: &V) -> Event {
    Event::default().event(kind).data(body.to_string())
}
async fn prices(app: &App, sub: Subscriptions, send: &mpsc::Sender<Event>) {
    let stocks = async {
        if sub.stocks.is_empty() {
            return;
        }
        let Ok(data)=rows(app,r#"SELECT DISTINCT t.symbol,t."assetClass" FROM "PinTicker" t JOIN "Pin" p ON p.id=t."pinId" WHERE t."pinId"=ANY($1::int[]) AND t."utcRemovedDateTime" IS NULL AND p."utcDeletedDateTime" IS NULL"#,&[&sub.stocks]).await else{return};
        let mut results = stream::iter(data)
            .map(|row| async move {
                super::stocks::quote(row["symbol"].as_str()?, row["assetClass"].as_str()?).await
            })
            .buffer_unordered(6);
        while let Some(v) = results.next().await {
            if let Some(quote) = v
                && send.send(event("stock", &quote)).await.is_err()
            {
                break;
            }
        }
    };
    let odds = async {
        let mut results = stream::iter(sub.odds)
            .map(|id| async move {
                let refs = markets::references(app, id).await.unwrap_or_default();
                let markets = stream::iter(refs.into_iter().take(4))
                    .map(markets::odds)
                    .buffered(4)
                    .filter_map(|r| async { r.ok().flatten() })
                    .collect::<Vec<_>>()
                    .await;
                json!({"pinId":id,"markets":markets})
            })
            .buffer_unordered(4);
        while let Some(m) = results.next().await {
            if send.send(event("odds", &m)).await.is_err() {
                break;
            }
        }
    };
    tokio::join!(stocks, odds);
}
async fn subscriptions(
    app: App,
    mut changes: watch::Receiver<Subscriptions>,
    send: mpsc::Sender<Event>,
) {
    let mut refresh = timer(45);
    loop {
        let selected = changes.borrow_and_update().clone();
        tokio::select! {
        changed=changes.changed()=>{if changed.is_err(){break}continue}
        _=prices(&app,selected,&send)=>()
        }
        tokio::select! {
        changed=changes.changed()=>if changed.is_err(){break},
        _=refresh.tick()=>()
        }
    }
}
// Keep audience-scoped events separate from the public pin stream. The
// receiver must still have the matching session when delivery takes place.
type Alert = (std::sync::Arc<HashSet<i32>>, std::sync::Arc<V>);
static ALERTS: LazyLock<broadcast::Sender<Alert>> = LazyLock::new(|| broadcast::channel(128).0);
pub(super) fn alert(ids: &[i32], payload: &V) {
    if ALERTS.receiver_count() > 0 {
        let _ = ALERTS.send((
            std::sync::Arc::new(ids.iter().copied().collect()),
            std::sync::Arc::new(payload.clone()),
        ));
    }
}
async fn counts(app: App, headers: HeaderMap, user: i32, send: mpsc::Sender<Event>) {
    let zone = crate::cookie(&headers, "tz").unwrap_or_else(|| "UTC".into());
    let mut alerts = ALERTS.subscribe();
    let mut last = (None, None);
    let mut refresh = timer(15);
    let q = Params::from([("limit".into(), "1".into())]);
    loop {
        tokio::select! {
        _=refresh.tick()=>{},
        item=alerts.recv()=>{
        if let Ok((ids,payload))=item&&ids.contains(&user){
        if auth::viewer(&app,&headers).await.ok()!=Some(user){break}
        if send.send(event("alert",&payload)).await.is_err(){break}
        }
        continue
        }
        }
        // Revalidate long-lived streams before sending any private counters.
        if auth::viewer(&app, &headers).await.ok() != Some(user) {
            break;
        }
        let (bell, inbox) = tokio::join!(
            crate::notifications::unread(&app, user, &zone),
            crate::messages::inbox_data(&app, user, &q)
        );
        let values = [
            ("notifications", bell.ok(), &mut last.0),
            (
                "messages",
                inbox.ok().and_then(|v| v["unreadCount"].as_i64()),
                &mut last.1,
            ),
        ];
        for (kind, value, prev) in values {
            if let Some(n) = value
                && value != *prev
            {
                if send
                    .send(event(kind, &json!({"unreadCount":n})))
                    .await
                    .is_err()
                {
                    return;
                }
                *prev = value
            }
        }
    }
}
type News = broadcast::Sender<(&'static str, V)>;
static NEWS: OnceLock<News> = OnceLock::new();
// One read across all open streams. No database polling without subscribers.
fn news(app: App) -> broadcast::Receiver<(&'static str, V)> {
    NEWS.get_or_init(|| {
        let (send, _) = broadcast::channel(128);
        tokio::spawn(poll(app, send.clone()));
        send
    })
    .subscribe()
}
async fn poll(app: App, send: News) {
    let mut timer = timer(5);
    let mut from = Utc::now();
    loop {
        timer.tick().await;
        let until = Utc::now();
        if send.receiver_count() == 0 {
            from = until;
            continue;
        }
        let Ok(changed) = rows(&app, include_str!("live.sql"), &[&from, &until]).await else {
            continue;
        };
        from = until;
        let mut kinds = HashMap::new();
        for r in changed {
            let Some(id) = r["id"].as_i64().map(|n| n as i32) else {
                continue;
            };
            let kind = match r["action"].as_str() {
                Some("remove") => {
                    let _ = send.send(("pin:remove", json!({"id":id})));
                    continue;
                }
                Some("save") => "pin:save",
                Some("favorite") => "pin:favorite",
                Some("unfavorite") => "pin:unfavorite",
                Some("like") => "pin:like",
                Some("unlike") => "pin:unlike",
                Some("view") => "pin:view",
                _ => "pin:update",
            };
            kinds.entry(id).or_insert(kind);
        }
        let ids = kinds.keys().copied().collect::<Vec<_>>();
        if let Ok(cards) = crate::pages::cards(&app, &ids, 0, None).await {
            for card in cards {
                if let Some(&kind) = card["id"].as_i64().and_then(|n| kinds.get(&(n as i32))) {
                    let _ = send.send((kind, card));
                }
            }
        }
    }
}
async fn open(State(app): State<App>, h: HeaderMap) -> Result<Response> {
    let viewer = auth::viewer(&app, &h).await?;
    let db = app.pool.get().await.map_err(db_error)?;
    let id: String = db
        .query_one("SELECT gen_random_uuid()::text", &[])
        .await
        .map_err(db_error)?
        .try_get(0)
        .map_err(db_error)?;
    drop(db);
    let (tx, rx) = mpsc::channel(64);
    let (settings, updates) = watch::channel(Subscriptions::default());
    tx.try_send(event("hello", &json!({"id":id})).retry(Duration::from_secs(5)))
        .map_err(db_error)?;
    {
        let mut all = CONNECTIONS.lock().map_err(|_| S::SERVICE_UNAVAILABLE)?;
        if all.len() >= 2048 {
            return Err(S::SERVICE_UNAVAILABLE);
        }
        all.insert(id.clone(), settings);
    }
    let mut changed = news(app.clone());
    let mut jobs = vec![tokio::spawn(subscriptions(
        app.clone(),
        updates,
        tx.clone(),
    ))];
    if viewer > 0 {
        jobs.push(tokio::spawn(counts(app, h, viewer, tx.clone())))
    }
    jobs.push(tokio::spawn(async move {
        let mut keep = timer(25);
        keep.tick().await;
        loop {
            let next = tokio::select! {
            _=keep.tick()=>event("ping",&json!(0)),
            value=changed.recv()=>match value{
            Ok((kind,pin))=>event(kind,&pin),
            Err(broadcast::error::RecvError::Lagged(_))=>continue,
            Err(_)=>break
            }
            };
            if tx.send(next).await.is_err() {
                break;
            }
        }
    }));
    let state = StreamState { id, rx, jobs };
    let events = stream::unfold(state, |mut state| async move {
        let item = state.rx.recv().await?;
        Some((Ok::<_, Infallible>(item), state))
    });
    Ok((PRIVATE, [("x-accel-buffering", "no")], Sse::new(events)).into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn subscription_bounds() {
        assert_eq!(
            ids(&json!({"pins":[1,"1",0,-3,"2","bad",99]})).unwrap(),
            vec![1, 2, 99]
        );
        assert_eq!(
            ids(&json!({"pins":(1..100).collect::<Vec<_>>()}))
                .unwrap()
                .len(),
            40
        );
        assert!(ids(&json!({})).is_err());
    }
    #[tokio::test]
    async fn dropped_stream_forgets_its_handle() {
        let (watch, _) = watch::channel(Subscriptions::default());
        let (_, rx) = mpsc::channel(1);
        let id = "disconnected-test".to_owned();
        CONNECTIONS.lock().unwrap().insert(id.clone(), watch);
        drop(StreamState {
            id: id.clone(),
            rx,
            jobs: vec![],
        });
        assert!(!CONNECTIONS.lock().unwrap().contains_key(&id));
    }
}

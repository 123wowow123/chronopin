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
fn volume(markets: &[V]) -> Option<f64> {
    let amount = markets
        .iter()
        .filter_map(|m| m["volume"].as_f64())
        .filter(|n| *n > 0.)
        .sum::<f64>();
    (amount > 0. && amount.is_finite()).then_some(amount)
}
const STORE_VOLUME: &str = r#"UPDATE "Pin" SET "marketVolume"=$2,"marketVolumeAt"=now()
 WHERE id=$1 AND "utcDeletedDateTime" IS NULL AND ("marketVolumeAt" IS NULL OR "marketVolumeAt"<=now()-interval '1 hour'
 OR "marketVolume" IS NULL OR abs("marketVolume"-$2)>0.02*"marketVolume")"#;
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
                if let Some(dollars) = volume(&markets)
                    && let Ok(db) = app.pool.get().await
                {
                    let _ = db.execute(STORE_VOLUME, &[&id, &dollars]).await;
                }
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
#[derive(Clone, Copy)]
struct Direct {
    actor: i32,
    peer: i32,
    mid: i32,
    kind: &'static str,
}
impl Direct {
    fn other(&self, user: i32) -> Option<i32> {
        if user == self.actor {
            Some(self.peer)
        } else if user == self.peer {
            Some(self.actor)
        } else {
            None
        }
    }
    async fn load(&self, app: &App, user: i32) -> Option<V> {
        let other = self.other(user)?;
        let db = app.pool.get().await.ok()?;
        let sql = include_str!("direct.sql")
            .replace("{message}", include_str!("../../sql/chat/message.sql"));
        let row = db
            .query_opt(&sql, &[&self.mid, &user, &other])
            .await
            .ok()??;
        let m: V = row.get(0);
        if self.kind == "read" {
            Some(
                json!({"kind":"read","conversationId":m["conversationId"],"userId":self.actor,"messageId":self.mid}),
            )
        } else {
            Some(json!({"kind":self.kind,"message":m,"with":row.get::<_,V>(1)}))
        }
    }
}
static DIRECT: LazyLock<broadcast::Sender<Direct>> = LazyLock::new(|| broadcast::channel(256).0);
pub(crate) fn direct(actor: i32, peer: i32, mid: i32, kind: &'static str) {
    if actor > 0 && peer > 0 && actor != peer && mid > 0 {
        let _ = DIRECT.send(Direct {
            actor,
            peer,
            mid,
            kind,
        });
    }
}
async fn counts(app: App, headers: HeaderMap, user: i32, send: mpsc::Sender<Event>) {
    let _presence = crate::messages::Presence::connected(user);
    let zone = crate::cookie(&headers, "tz").unwrap_or_else(|| "UTC".into());
    let mut alerts = ALERTS.subscribe();
    let mut direct = DIRECT.subscribe();
    let mut today = tokio::time::Instant::now();
    let mut last = (None, None);
    let mut refresh = timer(15);
    let q = Params::from([("limit".into(), "1".into())]);
    loop {
        let mut dm = None;
        let mut alert = None;
        tokio::select! {
            _=refresh.tick()=>{},
            item=alerts.recv()=>match item{
                Ok((ids,payload)) if ids.contains(&user)=>alert=Some(payload),
                _=>continue,
            },
            item=direct.recv()=>match item{
                Ok(message) if message.other(user).is_some()=>dm=Some(message),
                _=>continue,
            },
        }
        // Every private delivery checks the current session, including long-open streams.
        if auth::viewer(&app, &headers).await.ok() != Some(user) {
            break;
        }
        if let Some(message) = dm
            && let Some(data) = message.load(&app, user).await
            && send.send(event("dm", &data)).await.is_err()
        {
            break;
        }
        if let Some(payload) = alert
            && send.send(event("alert", &payload)).await.is_err()
        {
            break;
        }
        if tokio::time::Instant::now() >= today {
            today = tokio::time::Instant::now() + Duration::from_secs(60);
            if let Ok(db) = app.pool.get().await {
                let tz = zone.parse::<chrono_tz::Tz>().unwrap_or(chrono_tz::UTC);
                let _ = db
                    .query(include_str!("../../sql/today.sql"), &[&user, &tz.name()])
                    .await;
            }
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
                Some("view") => {
                    let _ = send.send(("pin:view", json!({"id":id,"viewCount":r["viewCount"]})));
                    continue;
                }
                _ => "pin:update",
            };
            kinds.entry(id).or_insert(kind);
        }
        let ids = kinds.keys().copied().collect::<Vec<_>>();
        for batch in ids.chunks(100) {
            if send.receiver_count() == 0 {
                break;
            }
            let Ok(cards) = crate::pages::cards(&app, batch, 0, None).await else {
                continue;
            };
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
    let db = app.db().await?;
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
    })
    .take_until(crate::shutdown::draining());
    Ok((PRIVATE, [("x-accel-buffering", "no")], Sse::new(events)).into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn market_volume_is_positive_and_finite() {
        assert_eq!(volume(&[json!({"volume":-4}), json!({})]), None);
        assert_eq!(
            volume(&[
                json!({"volume":23}),
                json!({"volume":77}),
                json!({"volume":null})
            ]),
            Some(100.)
        );
        assert!(volume(&[json!({"volume":f64::MAX}), json!({"volume":f64::MAX})]).is_none());
    }
    #[test]
    fn direct_only_targets_participants() {
        let signal = Direct {
            actor: 10,
            peer: 20,
            mid: 3,
            kind: "message",
        };
        assert_eq!(signal.other(10), Some(20));
        assert_eq!(signal.other(20), Some(10));
        assert_eq!(signal.other(30), None);
    }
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

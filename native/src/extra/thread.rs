use super::*;
use tokio_postgres::Transaction;
#[path = "../bin/jobs/releases.rs"]
mod releases;
use releases::releases;
pub(super) fn routes() -> Router<App> {
    Router::new().route("/api/pins/{id}/thread-suggestion", get(suggest).put(accept))
}
const ACCESS: &str = r#"SELECT p."userId"=$2 OR EXISTS(SELECT 1 FROM "User" u WHERE u.id=$2 AND u."utcDeletedDateTime" IS NULL AND u.role='admin'),
 p.title, p."parentId", coalesce(substring(p."sourceUrl" FROM 'myanimelist\.net/anime/(\d{1,9})'),(SELECT substring(url FROM 'myanimelist\.net/anime/(\d{1,9})') FROM "PinRating" WHERE "pinId"=p.id AND source='MyAnimeList'))::int
 FROM "Pin" p WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL"#;
const CANDIDATES: &str = r#"WITH RECURSIVE below(id) AS (SELECT $1::int UNION SELECT p.id FROM "Pin" p JOIN below b ON p."parentId"=b.id)
 SELECT p.id,p.title,extract(epoch from p."utcStartDateTime")::float8, p."utcStartDateTime"<a."utcStartDateTime",p."companyId"=a."companyId" AND NOT coalesce(p.id=ANY("pinDuplicateGroup"(a.id)),false) AND (p."utcStartDateTime",p.id)<(a."utcStartDateTime",a.id),
 CASE WHEN $2 THEN coalesce(substring(p."sourceUrl" FROM 'myanimelist\.net/anime/(\d{1,9})'), (SELECT substring(url FROM 'myanimelist\.net/anime/(\d{1,9})') FROM "PinRating" WHERE "pinId"=p.id AND source='MyAnimeList'))::int END
 FROM "Pin" a JOIN "Pin" p ON p."utcStartDateTime"<=a."utcStartDateTime" AND p."utcDeletedDateTime" IS NULL
 WHERE a.id=$1 AND p.id NOT IN (SELECT id FROM below)
 AND (($3 AND p."companyId"=a."companyId") OR ($2 AND (p."sourceUrl" LIKE '%myanimelist.net/anime/%' OR EXISTS(SELECT FROM "PinRating" WHERE "pinId"=p.id AND source='MyAnimeList'))))
 ORDER BY p."utcStartDateTime" DESC,p.id DESC"#;
struct Candidate {
    id: i32,
    title: String,
    time: f64,
    earlier: bool,
    same_company: bool,
    mal: Option<i32>,
}
struct Suggestion {
    mal: Option<i32>,
    current: Option<i32>,
    best: Option<Candidate>,
}
fn model<'a>(title: &str, rows: &'a [Candidate]) -> Option<&'a Candidate> {
    let (line, version) = releases(title).into_iter().next()?;
    rows.iter()
        .filter(|r| r.same_company)
        .filter_map(|r| {
            let v = releases(&r.title)
                .into_iter()
                .filter_map(|(l, v)| (l == line).then_some(v))
                .max()?;
            (v <= version).then_some((r, v))
        })
        .max_by(|(a, v), (b, w)| {
            a.time
                .total_cmp(&b.time)
                .then(v.cmp(w))
                .then(a.id.cmp(&b.id))
        })
        .map(|(r, _)| r)
}
async fn prequels(ids: &[i32]) -> Option<Vec<i32>> {
    if cfg!(test) || std::env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return None;
    }
    let mut out = vec![];
    for ids in ids.chunks(50) {
        let data=external::CLIENT.post("https://graphql.anilist.co").json(&json!({"query":"query ($ids:[Int]) {Page(page:1, perPage:50) { media(idMal_in:$ids,type:ANIME) { relations {edges { relationType node { type idMal } } } } } }","variables":{"ids":ids}})).send().await.ok()?.error_for_status().ok()?.json::<V>().await.ok()?;
        for media in data.pointer("/data/Page/media")?.as_array()? {
            for edge in media.pointer("/relations/edges")?.as_array()? {
                if edge["relationType"] == "PREQUEL"
                    && edge["node"]["type"] == "ANIME"
                    && let Some(id) = edge["node"]["idMal"]
                        .as_i64()
                        .and_then(|x| i32::try_from(x).ok())
                {
                    out.push(id)
                }
            }
        }
    }
    Some(out)
}
// Network lookups happen after releasing the transaction. On accept we
// re-read the complete candidate set and author in a serializable transaction.
async fn lookup(
    tx: &Transaction<'_>,
    id: i32,
    uid: i32,
    levels: &[Vec<i32>],
) -> Result<Suggestion> {
    let row = tx
        .query_opt(ACCESS, &[&id, &uid])
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?;
    if row.try_get::<_, Option<bool>>(0).map_err(db_error)? != Some(true) {
        return Err(S::FORBIDDEN);
    }
    let title: String = row.try_get(1).map_err(db_error)?;
    let current: Option<i32> = row.try_get(2).map_err(db_error)?;
    let mal: Option<i32> = row.try_get(3).map_err(db_error)?;
    let series = !releases(&title).is_empty();
    let mut rows = vec![];
    if series || mal.is_some() {
        for r in tx
            .query(CANDIDATES, &[&id, &mal.is_some(), &series])
            .await
            .map_err(db_error)?
        {
            rows.push(Candidate {
                id: r.get(0),
                title: r.get(1),
                time: r.get(2),
                earlier: r.get(3),
                same_company: r.get::<_, Option<bool>>(4).unwrap_or(false),
                mal: r.get(5),
            });
        }
    }
    let anime = mal.and_then(|m| {
        rows.iter()
            .find(|r| r.earlier && r.mal == Some(m))
            .or_else(|| {
                levels.iter().find_map(|ids| {
                    rows.iter()
                        .find(|r| r.mal.is_some_and(|i| ids.contains(&i)))
                })
            })
    });
    let best = anime.or_else(|| model(&title, &rows)).map(|r| r.id);
    Ok(Suggestion {
        mal,
        current,
        best: rows.into_iter().find(|r| Some(r.id) == best),
    })
}
async fn find(app: &App, id: i32, uid: i32) -> Result<(Suggestion, Vec<Vec<i32>>)> {
    let mut levels = vec![];
    let mut seen = HashSet::new();
    loop {
        let found = {
            let mut db = app.pool.get().await.map_err(db_error)?;
            let tx = db.transaction().await.map_err(db_error)?;
            lookup(&tx, id, uid, &levels).await?
        };
        let Some(mal) = found.mal else {
            return Ok((found, levels));
        };
        if levels.len() >= 12 || found.best.as_ref().is_some_and(|p| p.mal.is_some()) {
            return Ok((found, levels));
        }
        seen.insert(mal);
        let Some(mut ids) = prequels(levels.last().map(Vec::as_slice).unwrap_or(&[mal])).await
        else {
            return Ok((found, levels));
        };
        ids.retain(|n| seen.insert(*n));
        if ids.is_empty() {
            return Ok((found, levels));
        }
        levels.push(ids);
    }
}
async fn suggest(State(app): State<App>, Path(id): Path<i32>, h: HeaderMap) -> Result<Response> {
    let uid = actor(&app, &h, false).await?;
    let (found, _) = find(&app, id, uid).await?;
    let Some(parent) = found.best.filter(|p| Some(p.id) != found.current) else {
        return Ok(private(json!({})));
    };
    let current = if let Some(old) = found.current {
        rows(
            &app,
            r#"SELECT id,title FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#,
            &[&old],
        )
        .await?
        .pop()
    } else {
        None
    };
    Ok(private(
        json!({"parent":{"id":parent.id,"title":parent.title},"current":current}),
    ))
}
async fn accept(
    State(app): State<App>,
    Path(id): Path<i32>,
    h: HeaderMap,
    Json(input): Json<V>,
) -> Result<Response> {
    let uid = actor(&app, &h, true).await?;
    let (initial, levels) = find(&app, id, uid).await?;
    let requested = input["parentId"]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .or_else(|| input["parentId"].as_str()?.parse().ok())
        .ok_or(S::CONFLICT)?;
    if initial.best.as_ref().map(|p| p.id) != Some(requested) {
        return Err(S::CONFLICT);
    }
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db
        .build_transaction()
        .isolation_level(tokio_postgres::IsolationLevel::Serializable)
        .start()
        .await
        .map_err(db_error)?;
    let found = lookup(&tx, id, uid, &levels).await?;
    if initial.mal != found.mal
        || found.current == Some(requested)
        || found.best.map(|p| p.id) != Some(requested)
    {
        return Err(S::CONFLICT);
    }
    tx.execute(
        r#"UPDATE "Pin" SET "parentId"=$2,"utcUpdatedDateTime"=now() WHERE id=$1"#,
        &[&id, &requested],
    )
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    drop(db);
    crate::timeline::invalidate(&app).await;
    welcome_thread(&app, id).await;
    Ok(private(json!({"parentId":requested})))
}
fn thread_body(locale: &str) -> &'static str {
    match locale.split(['-', '_']).next().unwrap_or("en") {
        "ar" => "جديد · سلسلة تراقبها",
        "de" => "Neu · ein Thread, den du beobachtest",
        "es" => "Nuevo · un hilo que sigues",
        "fr" => "Nouveau · un fil que vous suivez",
        "hi" => "नया · एक थ्रेड जिसे आप देख रहे हैं",
        "id" => "Baru di utas yang Anda pantau",
        "it" => "Nuovo · un thread che segui",
        "ja" => "新着 · ウォッチ中のスレッド",
        "ko" => "새 핀 · 지켜보는 스레드",
        "ms" => "Baharu dalam utas yang anda tonton",
        "pt" => "Novo · uma thread que você acompanha",
        "ru" => "Новое · отслеживаемая цепочка",
        "th" => "ใหม่ · เธรดที่คุณติดตาม",
        "vi" => "Mới trong một chuỗi bạn đang quan sát",
        "zh" => "新内容 · 你关注的串",
        _ => "New in a thread you watch",
    }
}
fn update_body(locale: &str) -> &'static str {
    match locale.split(['-', '_']).next().unwrap_or("en") {
        "ar" => "تم التحديث · دبوس تراقبه",
        "de" => "Aktualisiert · ein Pin, den du beobachtest",
        "es" => "Actualizado · un pin que sigues",
        "fr" => "Mis à jour · un pin que vous suivez",
        "hi" => "अपडेट हुआ · एक पिन जिसे आप देख रहे हैं",
        "id" => "Diperbarui · pin yang Anda pantau",
        "it" => "Aggiornato · un pin che segui",
        "ja" => "更新されました · ウォッチ中のピン",
        "ko" => "업데이트됨 · 지켜보는 핀",
        "ms" => "Dikemas kini · pin yang anda tonton",
        "pt" => "Atualizado · um pin que você acompanha",
        "ru" => "Обновлён · отслеживаемый пин",
        "th" => "อัปเดตแล้ว · หมุดที่คุณติดตาม",
        "vi" => "Đã cập nhật · một ghim bạn đang quan sát",
        "zh" => "已更新 · 你关注的图钉",
        _ => "Updated · a pin you watch",
    }
}
pub(crate) async fn welcome_thread(app: &App, id: i32) {
    let Ok(db) = app.pool.get().await else { return };
    let rows = match db.query(include_str!("welcome.sql"), &[&id]).await {
        Ok(rows) => rows,
        Err(e) => {
            db_error(e);
            return;
        }
    };
    drop(db);
    dispatch(app, id, rows, false);
}
pub(super) fn dispatch(app: &App, id: i32, rows: Vec<tokio_postgres::Row>, updated: bool) {
    let (kind, body): (&str, fn(&str) -> &'static str) = if updated {
        ("update", update_body)
    } else {
        ("thread", thread_body)
    };
    let Some(first) = rows.first() else { return };
    let title: &str = first.get(2);
    let image = first
        .get::<_, Option<&str>>(3)
        .filter(|name| {
            name.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
                && !name.starts_with('/')
                && !name.contains("..")
        })
        .map(|name| {
            let base = std::env::var("NEXT_PUBLIC_THUMB_URL_PREFIX")
                .unwrap_or_else(|_| "https://img.chronopin.com/thumb/".into());
            format!("{}/{name}", base.trim_end_matches('/'))
        });
    let mut recipients = HashMap::<_, Vec<i32>>::new();
    for r in &rows {
        recipients
            .entry(body(r.get::<_, Option<&str>>(1).unwrap_or("en")))
            .or_default()
            .push(r.get(0));
    }
    let mut path = crate::pages::pin_path(id, title);
    if updated {
        path.push_str("#updates")
    }
    for (body, ids) in recipients {
        let payload = json!({"pinId":id,"type":kind,"title":title,"body":body,"url":path,"image":image,"tag":format!("pin-{id}-{kind}")});
        super::live::alert(&ids, &payload);
        let app = app.clone();
        tokio::spawn(async move {
            crate::admin::push::send(&app, &ids, &payload).await;
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thread_locale_fallback() {
        assert_eq!(thread_body("fr-CA"), thread_body("fr"));
        assert_ne!(thread_body("fr"), thread_body("en"));
        assert_eq!(thread_body("unknown"), thread_body("en"));
    }
    #[test]
    fn same_day_prefers_latest_eligible_version() {
        let mut rows = vec![];
        for (id, title) in [
            (1, "Claude Opus 4.5"),
            (2, "Claude Opus 4.1"),
            (3, "Claude Sonnet 4.6"),
            (4, "Claude Opus 4.9"),
        ] {
            rows.push(Candidate {
                id,
                title: title.to_owned(),
                time: 1.,
                earlier: true,
                same_company: true,
                mal: None,
            });
        }
        assert_eq!(model("Claude Opus 4.6", &rows).unwrap().id, 1);
        assert!(model("Other", &rows).is_none());
    }
}

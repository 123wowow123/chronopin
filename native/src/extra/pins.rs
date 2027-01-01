use super::*;
use sha2::{Digest, Sha256};
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/pins/thread/{id}", get(thread))
        .route("/api/pins/{id}/related", get(related))
        .route("/api/pins/{id}/subthread", get(subthread))
        .route("/api/pins/week-ahead", get(week))
        .route("/api/pins/hazards", get(hazards))
        .route("/api/pins/{id}/stocks", get(stock_history))
        .route("/api/pins/highlights", get(highlights))
        .route("/api/pins/sentiments", get(sentiments))
}
async fn week(State(app): State<App>, h: HeaderMap, Query(q): Query<Params>) -> Result<Response> {
    let user = auth::viewer(&app, &h).await?;
    if user == 0 {
        return Ok(private(json!({"watched":0,"pins":[]})));
    }
    let tz = q
        .get("tz")
        .and_then(|s| s.parse::<chrono_tz::Tz>().ok())
        .unwrap_or(chrono_tz::UTC);
    let mut pins = rows(&app, include_str!("week.sql"), &[&user, &tz.name()]).await?;
    let watched = pins
        .first()
        .and_then(|p| p["watched"].as_i64())
        .unwrap_or_default();
    for pin in &mut pins {
        timestamp(pin, "utcStartDateTime");
        if let Some(obj) = pin.as_object_mut() {
            obj.remove("watched");
        }
    }
    Ok(private(json!({"watched":watched,"pins":pins})))
}
async fn subthread(State(app): State<App>, h: HeaderMap, Path(id): Path<i32>) -> Result<Response> {
    let user = actor(&app, &h, false).await?;
    let row=rows(&app,r#"SELECT p.subthread,(p."parentId" IS NOT NULL) AS "hasParent", (p."userId"=$2 OR u.role='admin') AS permitted
 FROM "Pin" p JOIN "User" u ON u.id=$2 AND u."utcDeletedDateTime" IS NULL WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL"#,&[&id,&user]).await?.pop().ok_or(MISSING)?;
    if row["permitted"] != true {
        return Err(S::FORBIDDEN);
    }
    Ok(private(
        json!({"subthread":row["subthread"],"hasParent":row["hasParent"]}),
    ))
}
async fn sentiments(State(app): State<App>, h: HeaderMap) -> Result<Response> {
    let viewer = actor(&app, &h, false).await?;
    let db = app.db().await?;
    if db.query_opt(r#"SELECT 1 FROM "User" WHERE id=$1 AND role IN ('user','admin') AND "utcDeletedDateTime" IS NULL"#,&[&viewer]).await.map_err(db_error)?.is_none(){return Err(S::FORBIDDEN)}
    let result = db
        .query(include_str!("sentiments.sql"), &[])
        .await
        .map_err(db_error)?;
    drop(db);
    let out = tokio::task::spawn_blocking(move || -> Result<Vec<V>> {
        let mut out = vec![];
        for row in result {
            let title: &str = row.try_get(1).map_err(db_error)?;
            let desc: Option<&str> = row.try_get(2).map_err(db_error)?;
            let hash = hex::encode(Sha256::digest(format!(
                "{title}\n{}",
                desc.unwrap_or_default()
            )));
            if row.try_get::<_, Option<&str>>(3).map_err(db_error)? != Some(hash.as_str()) {
                out.push(
                    json!({"id":row.try_get::<_,i32>(0).map_err(db_error)?,"textHash":&hash[..12]}),
                );
                if out.len() >= 100_000 {
                    break;
                }
            }
        }
        Ok(out)
    })
    .await
    .map_err(db_error)??;
    Ok(private(out.into()))
}
pub(super) fn instant(raw: &str) -> Result<DateTime<Utc>> {
    if let Ok(t) = DateTime::parse_from_rfc3339(raw) {
        return Ok(t.to_utc());
    }
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|d| d.and_utc())
        .ok_or(BAD)
}
async fn hazards(State(app): State<App>, Query(q): Query<Params>) -> Result<Response> {
    let date = |name: &str| {
        q.get(name)
            .filter(|s| !s.is_empty())
            .map(|s| instant(s))
            .transpose()
    };
    let from = date("from")?;
    let to = date("to")?;
    let where_sql = r#"EXISTS(SELECT 1 FROM "PinTag" t WHERE t."pinId"=p.id AND t.name='Disaster' AND t.kind='category')
 AND p."utcDeletedDateTime" IS NULL AND ($1::timestamptz IS NULL OR p."utcStartDateTime">=$1)
 AND ($2::timestamptz IS NULL OR p."utcStartDateTime"<=$2)"#;
    let tracks = format!(
        r#"SELECT p.id AS "pinId",p.title,'track' AS kind,f.points FROM "Pin" p JOIN "PinFlightPath" f ON f."pinId"=p.id WHERE {where_sql} ORDER BY p."utcStartDateTime" DESC LIMIT 80"#
    );
    let polygons = format!(
        r#"SELECT p.id AS "pinId",p.title,s.geojson FROM "Pin" p JOIN "PinSiteShape" s ON s."pinId"=p.id WHERE {where_sql} AND s.geojson::text ~ '"kind": ?"(flood|wildfire)"' ORDER BY p."utcStartDateTime" DESC LIMIT 80"#
    );
    let args: &[&(dyn ToSql + Sync)] = &[&from, &to];
    let (mut all, areas) =
        tokio::try_join!(rows(&app, &tracks, args), rows(&app, &polygons, args))?;
    let out=tokio::task::spawn_blocking(move||{
 for mut area in areas{
 let mut features=area["geojson"]["features"].take();
 crate::api::shapes::features(&mut features,3000,true);
 for feature in features.as_array().into_iter().flatten(){
 let kind=&feature["properties"]["kind"];
 if matches!(kind.as_str(),Some("flood"|"wildfire")){
 all.push(json!({"pinId":area["pinId"],"title":area["title"],"kind":kind,"geometry":feature["geometry"]}));
 }
 }
 }
 json!({"shapes":all})
 }).await.map_err(db_error)?;
    Ok(public(out))
}

pub(crate) async fn related_ids(app: &App, id: i32) -> Result<Vec<i32>> {
    Ok(
        rows(app, include_str!("related.sql"), &[&id, &12_i64, &1500_i64])
            .await?
            .into_iter()
            .filter_map(|v| v["id"].as_i64().map(|x| x as i32))
            .collect(),
    )
}
async fn related(
    State(app): State<App>,
    Path(id): Path<i32>,
    Query(q): Query<Params>,
) -> Result<Response> {
    let ids = related_ids(&app, id).await?;
    let mut cards = crate::pages::cards(&app, &ids, 0, q.get("lang").map(String::as_str)).await?;
    for card in &mut cards {
        if let Some(V::String(text)) = card.as_object_mut().and_then(|o| o.remove("description"))
            && !text.is_empty()
        {
            card["safeDescription"] = ammonia::clean(&text).into()
        }
    }
    Ok(public(cards.into()))
}
#[derive(Clone, Copy)]
struct Node {
    id: i32,
    parent: Option<i32>,
    sub: bool,
}
fn order(nodes: Vec<Node>) -> Vec<(i32, i32, bool)> {
    // Rows arrive oldest first. Only a side branch or a flagged subthread
    // increases indentation. Cycles cannot cause recursive stack growth.
    let ids: HashSet<_> = nodes.iter().map(|n| n.id).collect();
    let mut children = HashMap::<i32, Vec<Node>>::new();
    let mut stack = vec![];
    for n in nodes {
        if let Some(parent) = n.parent.filter(|id| ids.contains(id)) {
            children.entry(parent).or_default().push(n);
        } else {
            stack.push((n.id, 0, false))
        }
    }
    stack.reverse();
    let mut result = vec![];
    while let Some((id, level, sub)) = stack.pop() {
        result.push((id, level, sub));
        if let Some(kids) = children.remove(&id) {
            let branch = kids.iter().filter(|n| !n.sub).count() > 1;
            stack.extend(
                kids.into_iter()
                    .rev()
                    .map(|n| (n.id, level + i32::from(branch || n.sub), n.sub)),
            );
        }
    }
    result
}
pub(super) async fn thread_order(app: &App, id: i32) -> Result<Vec<(i32, i32, bool)>> {
    let db = app.db().await?;
    let sql = concat!(include_str!("thread.sql"), " ORDER BY start,id");
    let mut nodes = vec![];
    for row in db.query(sql, &[&id]).await.map_err(db_error)? {
        nodes.push(Node {
            id: row.try_get(0).map_err(db_error)?,
            parent: row.try_get(1).map_err(db_error)?,
            sub: row.try_get(3).map_err(db_error)?,
        });
    }
    drop(db);
    Ok(order(nodes))
}
async fn thread(State(app): State<App>, Path(id): Path<i32>) -> Result<Response> {
    let sorted = thread_order(&app, id).await?;
    if sorted.is_empty() {
        return Ok(Json(json!({"pins":[],"queryCount":0})).into_response());
    }
    let ids: Vec<i32> = sorted.iter().map(|n| n.0).collect();
    let at = ids.iter().position(|&n| n == id).unwrap_or_default() as i32;
    let indexes: HashMap<i32, _> = sorted
        .into_iter()
        .enumerate()
        .map(|(i, (id, level, sub))| (id, (at - i as i32, level, sub)))
        .collect();
    let mut pins = crate::pages::cards(&app, &ids, 0, None).await?;
    for pin in &mut pins {
        if let Some((rank, level, sub)) = pin["id"].as_i64().and_then(|n| indexes.get(&(n as i32)))
        {
            pin["reverseOrder"] = (*rank).into();
            pin["threadLevel"] = (*level).into();
            pin["subthread"] = (*sub).into();
        }
    }
    Ok(Json(json!({"pins":pins})).into_response())
}

pub(crate) async fn stock_history(State(app): State<App>, Path(id): Path<i32>) -> Result<Json<V>> {
    let mut stocks = rows(&app, include_str!("pin_stocks.sql"), &[&id]).await?;
    for item in &mut stocks {
        timestamp(&mut item["posted"], "at");
        for p in item["starts"].as_array_mut().into_iter().flatten() {
            timestamp(p, "utcStartDateTime");
            timestamp(&mut p["price"], "at")
        }
    }
    Ok(Json(json!({"stocks":stocks})))
}
async fn thumbnails(app: &App, list: &mut [V], lang: Option<&str>) -> Result<()> {
    if list.is_empty() {
        return Ok(());
    }
    let ids: Vec<i32> = list
        .iter()
        .filter_map(|v| v["id"].as_i64().map(|n| n as i32))
        .collect();
    let pics=rows(app,r#"SELECT p.id,m."thumbName",m."originalUrl",c."logoUrl"
 FROM "Pin" p LEFT JOIN "Company" c ON c.id=p."companyId"
 LEFT JOIN LATERAL (SELECT m."thumbName",CASE WHEN m.type='1' THEN m."originalUrl" END AS "originalUrl"
 FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId" WHERE pm."pinId"=p.id AND pm."utcDeletedDateTime" IS NULL
 ORDER BY pm.weight DESC,m.type='3' DESC,pm.id LIMIT 1) m ON true WHERE p.id=ANY($1::integer[])"#,&[&ids]).await?;
    for p in list.iter_mut() {
        timestamp(p, "utcStartDateTime");
        timestamp(p, "utcCreatedDateTime");
        if let Some(pic) = pics.iter().find(|r| r["id"] == p["id"]) {
            if !pic["thumbName"].is_null() || !pic["originalUrl"].is_null() {
                p["thumbName"] = pic["thumbName"].clone();
                p["originalUrl"] = pic["originalUrl"].clone();
            } else if let Some(logo) = pic["logoUrl"].as_str().filter(|v| !v.is_empty()) {
                p["logo"] = true.into();
                p["thumbName"] = V::Null;
                p["originalUrl"] = logo.into();
            }
        }
        if let Some(obj) = p.as_object_mut()
            && let Some(links) = obj.remove("referenceUrls")
        {
            let source = obj.remove("sourceUrl").unwrap_or_default();
            let market = std::iter::once(&source)
                .chain(links.as_array().into_iter().flatten())
                .filter_map(V::as_str)
                .any(|s| super::markets::parse(s).is_some());
            obj.insert("hasMarket".into(), market.into());
        }
    }
    let db = app.db().await?;
    crate::timeline::translate(&db, list, &ids, lang).await
}
pub(crate) async fn highlights(
    State(app): State<App>,
    h: HeaderMap,
    Query(q): Query<Params>,
) -> Result<Json<V>> {
    let min = crate::api::counts::confidence(&app).await?;
    let a: &[&(dyn ToSql + Sync)] = &[&3_i32, &12_i64, &min];
    let b: &[&(dyn ToSql + Sync)] = &[&12_i64, &min];
    let (mut top, mut new) = tokio::try_join!(
        rows(&app, include_str!("trending.sql"), a),
        rows(&app, include_str!("newest.sql"), b)
    )?;
    let lang = q
        .get("lang")
        .cloned()
        .or_else(|| crate::cookie(&h, "locale"));
    tokio::try_join!(
        thumbnails(&app, &mut top, lang.as_deref()),
        thumbnails(&app, &mut new, lang.as_deref())
    )?;
    Ok(Json(
        json!({"trending":{"pins":top,"days":3},"newPins":new,"minConfidence":min}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thread_depth_and_cycles() {
        let node = |id, parent, sub| Node { id, parent, sub };
        assert_eq!(
            order(vec![
                node(1, None, true),
                node(2, Some(1), false),
                node(3, Some(1), true),
                node(4, Some(2), false),
                node(5, Some(2), false)
            ]),
            vec![
                (1, 0, false),
                (2, 0, false),
                (4, 1, false),
                (5, 1, false),
                (3, 1, true)
            ]
        );
        assert!(order(vec![node(1, Some(2), false), node(2, Some(1), false)]).is_empty());
    }
}

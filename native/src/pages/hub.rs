use super::*;
use crate::{db_error, social::actor};
use deadpool_postgres::Transaction;
use tokio_postgres::{Error, error::SqlState};
pub(super) fn routes() -> Router<App> {
    Router::new().route("/api/admin/company-hub", get(load).put(save))
}
fn problem(e: Error) -> StatusCode {
    match e.code() {
        Some(code) if code == &SqlState::UNIQUE_VIOLATION => StatusCode::CONFLICT,
        Some(code) if code == &SqlState::FOREIGN_KEY_VIOLATION => BAD,
        _ => db_error(e),
    }
}
fn positive(v: &Value) -> Result<i32> {
    v.as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|&n| n > 0)
        .ok_or(BAD)
}
fn required<'a>(row: &'a Value, k: &str, n: usize) -> Result<&'a str> {
    row[k]
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.encode_utf16().count() <= n && !s.contains('\0'))
        .map(str::trim)
        .ok_or(BAD)
}
fn properties<'a>(row: &'a Value, k: &str) -> Result<&'a [Value]> {
    if row[k].is_null() {
        Ok(&[])
    } else {
        row[k].as_array().map(Vec::as_slice).ok_or(BAD)
    }
}
fn validate(list: &[Value], depth: u8) -> Result<()> {
    if depth > 5 || list.len() > i16::MAX as usize {
        return Err(BAD);
    }
    for p in list {
        required(p, "name", 200)?;
        for (key, max) in [("summary", 400), ("overview", 8000)] {
            if !p[key].is_null()
                && !p[key]
                    .as_str()
                    .is_some_and(|s| !s.contains('\0') && s.encode_utf16().count() <= max)
            {
                return Err(BAD);
            }
        }
        let facts = properties(p, "facts")?;
        if facts.len() > 30 {
            return Err(BAD);
        }
        for f in facts {
            required(f, "label", 80)?;
            required(f, "value", 400)?;
            if !f["pinId"].is_null() {
                positive(&f["pinId"])?;
            }
        }
        for m in properties(p, "milestones")? {
            positive(&m["pinId"])?;
            required(m, "label", 80)?;
        }
        for id in properties(p, "pinIds")? {
            positive(id)?;
        }
        if !p["children"].is_null() {
            validate(properties(p, "children")?, depth + 1)?;
        }
    }
    Ok(())
}
// Each seed includes its ancestors, same-author continuations, and related
// company or explicitly listed pins. UNION terminates even with cyclic data.
const TREE: &str = r#"WITH RECURSIVE listed AS (
 SELECT l.* FROM "CompanyProductPin" l JOIN "CompanyProduct" p ON p.id=l."productId" WHERE p."companyId"=$1
), above(product,id,parent,author) AS (
 SELECT l."productId",p.id,p."parentId",p."userId" FROM listed l JOIN "Pin" p ON p.id=l."pinId" WHERE p."utcDeletedDateTime" IS NULL
 UNION SELECT a.product,p.id,p."parentId",p."userId" FROM above a JOIN "Pin" p ON p.id=a.parent WHERE p."utcDeletedDateTime" IS NULL
), branch(product,id,author,keep) AS (
 SELECT product,id,author,true FROM above
 UNION SELECT b.product,p.id,p."userId",b.keep AND p."userId" IS NOT DISTINCT FROM b.author FROM branch b JOIN "Pin" p ON p."parentId"=b.id WHERE p."utcDeletedDateTime" IS NULL
), selected AS (
 SELECT DISTINCT b.product,p.id FROM branch b JOIN "Pin" p ON p.id=b.id WHERE b.keep OR p."companyId"=$1 OR p.id IN(SELECT "pinId" FROM listed)
), cards AS (
 SELECT s.product,p.id,p.title,left(p.description,200) AS description,p."utcStartDateTime",p."allDay",m."thumbName",m."originalUrl" FROM selected s JOIN "Pin" p ON p.id=s.id
 LEFT JOIN LATERAL (SELECT m."thumbName",CASE WHEN m.type='1' THEN m."originalUrl" END AS "originalUrl" FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId"
 WHERE pm."pinId"=p.id AND pm."utcDeletedDateTime" IS NULL ORDER BY m.type='1' DESC,pm.weight DESC,pm.id LIMIT 1)m ON true
)
SELECT p."parentId",jsonb_build_object('id',p.id,'name',p.name,'summary',p.summary,'overview',p.overview,'facts',p.facts,
'pinIds',coalesce((SELECT json_agg(l."pinId" ORDER BY l."pinId") FROM listed l WHERE l."productId"=p.id),'[]'),
'milestones',coalesce((SELECT json_agg(json_build_object('pinId',l."pinId",'label',l."milestoneLabel") ORDER BY l."pinId") FROM listed l WHERE l."productId"=p.id AND l."milestoneLabel" IS NOT NULL),'[]'),
'pins',coalesce((SELECT json_agg(to_jsonb(c)-'product' ORDER BY c."utcStartDateTime",c.id) FROM cards c WHERE c.product=p.id),'[]'))
FROM "CompanyProduct" p WHERE p."companyId"=$1 ORDER BY p.rank,p.name"#;
fn nest(
    children: &mut HashMap<Option<i32>, Vec<Value>>,
    parent: Option<i32>,
    depth: u8,
) -> Result<Vec<Value>> {
    let mut list = children.remove(&parent).unwrap_or_default();
    if depth > 24 {
        return Err(BAD);
    }
    for v in &mut list {
        v["children"] = Value::Array(nest(children, Some(positive(&v["id"])?), depth + 1)?);
    }
    Ok(list)
}
async fn tree(tx: &Transaction<'_>, company: i32, name: &str) -> Result<Value> {
    let hub = tx
        .query_opt(
            r#"SELECT "pinId" FROM "CompanyHub" WHERE "companyId"=$1"#,
            &[&company],
        )
        .await
        .map_err(db_error)?
        .map(|r| r.get::<_, i32>(0));
    let mut children = HashMap::<Option<i32>, Vec<Value>>::new();
    for row in tx.query(TREE, &[&company]).await.map_err(db_error)? {
        children.entry(row.get(0)).or_default().push(row.get(1));
    }
    let products = nest(&mut children, None, 0)?;
    Ok(json!({"hubPinId":hub,"tree":{"companyId":company,"companyName":name,"products":products}}))
}
async fn replace(tx: &Transaction<'_>, company: i32, v: &Value) -> Result<()> {
    let hub = positive(&v["hubPinId"])?;
    let products = properties(v, "products")?;
    validate(products, 0)?;
    let owner:Option<i32>=tx.query_opt(r#"SELECT "companyId" FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR SHARE"#,&[&hub]).await.map_err(db_error)?.ok_or(MISSING)?.get(0);
    if owner != Some(company) {
        return Err(BAD);
    }
    tx.execute(
        r#"DELETE FROM "CompanyProduct" WHERE "companyId"=$1"#,
        &[&company],
    )
    .await
    .map_err(db_error)?;
    tx.execute(r#"INSERT INTO "CompanyHub"("companyId","pinId") VALUES($1,$2) ON CONFLICT("companyId") DO UPDATE SET "pinId"=$2"#,&[&company,&hub]).await.map_err(problem)?;
    let mut todo = vec![(None::<i32>, products)];
    while let Some((parent, nodes)) = todo.pop() {
        for (rank, p) in nodes.iter().enumerate() {
            let name = field(p, "name").trim();
            let summary = p["summary"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let overview = p["overview"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let facts = json!(items(p, "facts"));
            let product:i32=tx.query_one(r#"INSERT INTO "CompanyProduct"("companyId","parentId",name,summary,overview,facts,rank) VALUES($1,$2,$3,$4,$5,$6,$7) RETURNING id"#,&[&company,&parent,&name,&summary,&overview,&facts,&(rank as i16)]).await.map_err(problem)?.get(0);
            let mut labels = BTreeMap::new();
            for id in items(p, "pinIds") {
                labels.insert(positive(id)?, None);
            }
            for m in items(p, "milestones") {
                labels.insert(positive(&m["pinId"])?, Some(field(m, "label").trim()));
            }
            for (pin, label) in labels {
                tx.execute(r#"INSERT INTO "CompanyProductPin"("productId","pinId","milestoneLabel") VALUES($1,$2,$3)"#,&[&product,&pin,&label]).await.map_err(problem)?;
            }
            todo.push((Some(product), items(p, "children")));
        }
    }
    Ok(())
}
async fn request(app: App, h: HeaderMap, name: &str, input: Option<&Value>) -> Result<Response> {
    let user = actor(&app, &h, input.is_some()).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    operations::admin(&tx, user).await?;
    if name.trim().is_empty() {
        return Err(BAD);
    }
    let sql = if input.is_some() {
        r#"SELECT id,name::text FROM "Company" WHERE name=$1::text::citext FOR UPDATE"#
    } else {
        r#"SELECT id,name::text FROM "Company" WHERE name=$1::text::citext FOR SHARE"#
    };
    let company = tx
        .query_opt(sql, &[&name.trim()])
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?;
    let id: i32 = company.get(0);
    if let Some(v) = input {
        replace(&tx, id, v).await?
    }
    let result = tree(&tx, id, company.get(1)).await?;
    tx.commit().await.map_err(db_error)?;
    drop(db);
    if input.is_some() {
        timeline::invalidate(&app).await
    }
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(result)).into_response())
}
async fn load(State(app): State<App>, h: HeaderMap, Query(q): Query<Params>) -> Result<Response> {
    request(
        app,
        h,
        q.get("company").map(String::as_str).unwrap_or_default(),
        None,
    )
    .await
}
async fn save(State(app): State<App>, h: HeaderMap, Json(v): Json<Value>) -> Result<Response> {
    request(app, h, field(&v, "company"), Some(&v)).await
}

// A compact directory on the hub pin. Thread details live on product pages.
pub(super) async fn directory(app: &App, pin: i32) -> Result<String> {
    let db = app.pool.get().await.map_err(db_error)?;
    let rows=db.query(r#"WITH RECURSIVE products AS (
 SELECT c.name::text AS company,p.id,p.name,p.summary,ARRAY[p.rank::int,p.id] AS position FROM "CompanyHub" h JOIN "Company" c ON c.id=h."companyId"
 JOIN "CompanyProduct" p ON p."companyId"=c.id AND p."parentId" IS NULL WHERE h."pinId"=$1
 UNION ALL SELECT b.company,p.id,p.name,p.summary,b.position||ARRAY[p.rank::int,p.id] FROM products b JOIN "CompanyProduct" p ON p."parentId"=b.id WHERE cardinality(b.position)<12)
 SELECT company,name::text,summary::text,cardinality(position)/2 FROM products ORDER BY position"#,&[&pin]).await.map_err(db_error)?;
    if rows.is_empty() {
        return Ok(String::new());
    }
    let mut html = String::from("<section class=\"workspace\"><h2>Products</h2>");
    for row in rows {
        let depth: i32 = row.get(3);
        let name: &str = row.get(1);
        let company: &str = row.get(0);
        let _ = write!(
            html,
            r#"<p class="product-depth-{depth}"><a href="/company/{}/{}"><strong>{}</strong></a>"#,
            component(&topic_slug(company)),
            component(&topic_slug(name)),
            esc(name)
        );
        if let Some(summary) = row.get::<_, Option<&str>>(2) {
            let _ = write!(html, "<br>{}", esc(summary));
        }
        html.push_str("</p>");
    }
    html.push_str("</section>");
    Ok(html)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_invalid_products_before_replacement() {
        for product in [
            json!({"name":" "}),
            json!({"name":"Device","milestones":[{"pinId":0,"label":"Start"}]}),
            json!({"name":"Device","facts":[{"label":"Size","value":""}]}),
            json!({"name":"Device","children":{"name":"Phone"}}),
            json!({"name":"Device","pinIds":[2147483648_i64]}),
        ] {
            assert_eq!(validate(&[product], 0), Err(BAD));
        }
        let mut leaf = json!({"name":"Phone","milestones":[{"pinId":2,"label":"Launch"}]});
        for _ in 0..5 {
            leaf = json!({"name":"Product","children":[leaf]});
        }
        assert!(validate(std::slice::from_ref(&leaf), 0).is_ok());
        assert_eq!(
            validate(&[json!({"name":"Top","children":[leaf]})], 0),
            Err(BAD)
        );
    }

    #[test]
    fn unreachable_branches_never_become_roots() {
        let mut groups = HashMap::from([
            (None, vec![json!({"id":1})]),
            (Some(1), vec![json!({"id":2})]),
            (Some(3), vec![json!({"id":3})]),
            (Some(99), vec![json!({"id":4})]),
        ]);
        let products = nest(&mut groups, None, 0).unwrap();
        assert_eq!(
            products,
            [json!({"id":1,"children":[{"id":2,"children":[]}]})]
        );
    }
}

use super::*;
use crate::social::actor;
// CC0 timezone map from tz-lookup. The first level covers 48 by 24 cells,
// with a quadtree under each mixed cell. See tz-LICENSE.
pub(crate) fn zone(lat: f64, lon: f64) -> Option<&'static str> {
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }
    if lat == 90.0 {
        return Some("Etc/GMT");
    }
    static ZONES: LazyLock<Vec<&str>> =
        LazyLock::new(|| include_str!("zones.txt").lines().collect());
    let map = include_bytes!("tzdata.txt");
    let mut x = 48. * (180. + lon) / 360.00000000000006;
    let mut y = 24. * (90. - lat) / 180.00000000000003;
    let mut pos = 96 * y as usize + 2 * x as usize;
    let mut base = 2304;
    loop {
        let index = (usize::from(*map.get(pos)?) * 56 + usize::from(*map.get(pos + 1)?))
            .checked_sub(1995)?;
        if index + ZONES.len() >= 3136 {
            return ZONES.get(index + ZONES.len() - 3136).copied();
        }
        base += index * 8;
        x = x.fract() * 2.;
        y = y.fract() * 2.;
        pos = base + 4 * y as usize + 2 * x as usize;
        base += 8;
    }
}
pub(super) async fn read(State(app): State<App>, h: HeaderMap) -> Result<Response> {
    let id = actor(&app, &h, false).await?;
    let db = app.pool.get().await.map_err(db_error)?;
    let row=db.query_one(r#"SELECT json_build_object('time',to_char("birthTime",'HH24:MI'),'latitude',"birthLatitude",'longitude',"birthLongitude",'placeName',"birthPlaceName",'timeZone',"birthTimeZone")
 FROM (SELECT $1::int AS "userId") r LEFT JOIN "UserBirth" USING ("userId")"#,&[&id]).await.map_err(db_error)?;
    Ok(([PRIVATE], Json(row.get::<_, Value>(0))).into_response())
}
pub(super) async fn write(
    State(app): State<App>,
    h: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Response> {
    let id = actor(&app, &h, true).await?;
    if !body.is_object() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let time = body["time"].as_str().filter(|s| !s.is_empty());
    if !body["time"].is_null()
        && body["time"] != ""
        && !time
            .is_some_and(|t| t.len() == 5 && chrono::NaiveTime::parse_from_str(t, "%H:%M").is_ok())
    {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"code":"birth.time","message":"time must be HH:MM (24-hour) or null."})),
        )
            .into_response());
    }
    let place = &body["place"];
    let (lat, lon, name, tz) = if place.is_null() {
        (None, None, None, None)
    } else {
        let coord = |key: &str, max: f64| {
            place[key]
                .as_f64()
                .filter(|n| n.abs() <= max)
                .map(|n| (100. * n + 0.5).floor() / 100.)
        };
        let name = place["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let (x, y) = (coord("latitude", 90.), coord("longitude", 180.));
        if x.is_none()
            || y.is_none()
            || (!place["name"].is_null() && !place["name"].is_string())
            || name.is_some_and(|s| s.encode_utf16().count() > 200 || s.contains('\0'))
        {
            return Ok((
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"code":"birth.place","message":"Invalid place coordinates or name."})),
            )
                .into_response());
        }
        (x, y, name, x.zip(y).and_then(|(a, b)| zone(a, b)))
    };
    let c = app.pool.get().await.map_err(db_error)?;
    if time.is_none() && lat.is_none() {
        c.execute(r#"DELETE FROM "UserBirth" WHERE "userId"=$1"#, &[&id])
            .await
            .map_err(db_error)?;
    } else {
        c.execute(r#"INSERT INTO "UserBirth" ("userId","birthTime","birthLatitude","birthLongitude","birthPlaceName","birthTimeZone") VALUES ($1,$2::text::time,$3,$4,$5,$6)
 ON CONFLICT ("userId") DO UPDATE SET "birthTime"=excluded."birthTime","birthLatitude"=excluded."birthLatitude","birthLongitude"=excluded."birthLongitude","birthPlaceName"=excluded."birthPlaceName","birthTimeZone"=excluded."birthTimeZone","utcUpdatedDateTime"=now()"#,&[&id,&time,&lat,&lon,&name,&tz]).await.map_err(db_error)?;
    }
    Ok((
        [PRIVATE],
        Json(json!({"time":time,"latitude":lat,"longitude":lon,"placeName":name,"timeZone":tz})),
    )
        .into_response())
}
#[test]
fn zones() {
    for (lat, lon, name) in [
        (34.05, -118.24, "America/Los_Angeles"),
        (35.67, 139.65, "Asia/Tokyo"),
        (51.5, -0.1, "Europe/London"),
        (90., 0., "Etc/GMT"),
    ] {
        assert_eq!(zone(lat, lon), Some(name));
    }
    assert_eq!(zone(91., 0.), None);
}

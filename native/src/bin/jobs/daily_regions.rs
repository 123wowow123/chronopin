use super::*;
const ACTIVE0: &str = r#"
    WITH "active" AS (
      SELECT substring("viewer" FROM 3)::int AS "id" FROM "PinView" WHERE "viewer" ~ '^u:[0-9]{1,9}$' AND "day" > current_date - $1::int
      UNION SELECT "userId" FROM "Comment" WHERE "utcCreatedDateTime" > now() - make_interval(days => $1)
    ), "located" AS (
      SELECT "u"."locationName" AS "place", avg("u"."locationLatitude") AS "latitude", avg("u"."locationLongitude") AS "longitude", count(*)::int AS "users"
      FROM "User" AS "u" JOIN "active" AS "a" ON "a"."id" = "u"."id"
      WHERE "u"."utcDeletedDateTime" IS NULL AND "u"."locationLatitude" IS NOT NULL
      GROUP BY 1
    )
    SELECT "l".*,
      (SELECT count(*)::int FROM "Pin" AS "p"
        WHERE "p"."utcDeletedDateTime" IS NULL AND "p"."location" IS NOT NULL
          AND "p"."utcStartDateTime" BETWEEN now() AND now() + interval '60 days'
          AND ST_DWithin("p"."location", ST_SetSRID(ST_MakePoint("l"."longitude", "l"."latitude"), 4326)::geography, $2::int * 1000)) AS "upcomingNearby"
    FROM "located" AS "l"
    ORDER BY "l"."users" DESC
    LIMIT 25"#;
const ACTIVE1: &str = r#"
    SELECT count(DISTINCT "u"."id")::int AS "unlocated" FROM "User" AS "u"
    WHERE "u"."utcDeletedDateTime" IS NULL AND "u"."locationLatitude" IS NULL AND "u"."id" IN (
      SELECT substring("viewer" FROM 3)::int FROM "PinView" WHERE "viewer" ~ '^u:[0-9]{1,9}$' AND "day" > current_date - $1::int
      UNION SELECT "userId" FROM "Comment" WHERE "utcCreatedDateTime" > now() - make_interval(days => $1))"#;
const TRAFFIC0: &str = r#"
    WITH "t" AS (
      SELECT concat_ws(', ', "city", "region", "country") AS "place", min("country") AS "country",
        avg("latitude") AS "latitude", avg("longitude") AS "longitude",
        count(DISTINCT "viewer")::int AS "viewers", count(DISTINCT "userId")::int AS "users", count(*)::int AS "views"
      FROM "PinView"
      WHERE "ip" IS NOT NULL AND "city" IS NOT NULL AND "latitude" IS NOT NULL AND "longitude" IS NOT NULL
        AND "day" > current_date - $1::int
      GROUP BY 1
      HAVING count(DISTINCT "viewer") >= $3::int
    )
    SELECT "t".*,
      (SELECT count(*)::int FROM "Pin" AS "p"
        WHERE "p"."utcDeletedDateTime" IS NULL AND "p"."location" IS NOT NULL
          AND "p"."utcStartDateTime" BETWEEN now() AND now() + interval '60 days'
          AND ST_DWithin("p"."location", ST_SetSRID(ST_MakePoint("t"."longitude", "t"."latitude"), 4326)::geography, $2::int * 1000)) AS "upcomingNearby"
    FROM "t"
    ORDER BY "t"."viewers" DESC, "t"."views" DESC
    LIMIT 25"#;
const TRAFFIC1: &str = r#"SELECT count(DISTINCT "viewer")::int AS "unplaced" FROM "PinView" WHERE "day" > current_date - $1::int AND ("ip" IS NULL OR "city" IS NULL)"#;
const COMPANY0: &str = r#"
    WITH "w" ("wanted") AS (SELECT unnest($1::text[])),
    "m" AS (
      SELECT "w"."wanted", "c"."id", "c"."name"::text AS "name"
      FROM "w" JOIN "Company" AS "c"
        ON lower("c"."name") = lower("w"."wanted")
        OR lower("c"."name") LIKE lower("w"."wanted") || ' %'
    )
    SELECT "w"."wanted",
      (SELECT json_agg(json_build_object('id', "m"."id", 'name', "m"."name")) FROM "m" WHERE "m"."wanted" = "w"."wanted") AS "companies",
      count("p"."id")::int AS "pins",
      count("p"."id") FILTER (WHERE "p"."utcStartDateTime" > now())::int AS "future",
      count("p"."id") FILTER (WHERE "p"."utcStartDateTime" > now() AND "p"."utcStartDateTime" <= now() + interval '90 days')::int AS "next90",
      max("p"."utcCreatedDateTime") AS "lastPosted",
      max("p"."utcStartDateTime") FILTER (WHERE "p"."utcStartDateTime" <= now()) AS "latestEvent"
    FROM "w"
      LEFT JOIN "m" ON "m"."wanted" = "w"."wanted"
      LEFT JOIN "Pin" AS "p" ON "p"."companyId" = "m"."id" AND "p"."utcDeletedDateTime" IS NULL
    GROUP BY "w"."wanted""#;
const THIN0: &str = r#"
    WITH "s" AS (
      SELECT "p"."id", "p"."title", "p"."utcStartDateTime", "p"."sourceUrl",
        coalesce((SELECT "textLength" FROM "PinSearchQuality" WHERE "pinId"=p.id),0)::int AS "textLength", coalesce((SELECT "sourceCount" FROM "PinSearchQuality" WHERE "pinId"=p.id),0)::int AS "sources",
        "u"."userName"::text AS "author",
        COALESCE(lower(ltrim("u"."userName"::text, '@')) = ANY($1::text[]), false) AS "editable",
        COALESCE("p"."utcUpdatedDateTime", "p"."utcCreatedDateTime") AS "lastChanged",
        COALESCE("v"."views", 0)::int AS "views"
      FROM "Pin" AS "p" LEFT JOIN "User" AS "u" ON "u"."id" = "p"."userId"
      LEFT JOIN (SELECT "pinId", count(*) AS "views" FROM "PinView" WHERE "day" > current_date - $7::int GROUP BY "pinId") AS "v" ON "v"."pinId" = "p"."id"
      WHERE "p"."utcDeletedDateTime" IS NULL AND NOT "p"."id" = ANY($4::int[])
        AND COALESCE("p"."utcUpdatedDateTime", "p"."utcCreatedDateTime") < now() - make_interval(days => $2)
        AND NOT EXISTS (SELECT 1 FROM "PinRevisit" AS "v" WHERE "v"."pinId" = "p"."id" AND "v"."utcResolvedDateTime" IS NULL)
    )
    SELECT *, count(*) OVER ()::int AS "total" FROM "s"
    WHERE "textLength" < $5 OR "sources" < $6
    ORDER BY "editable" DESC, "views" DESC, ("textLength" < $5 AND "sources" < $6) DESC,
      ("utcStartDateTime" >= now()) DESC NULLS LAST, "textLength", "lastChanged"
    LIMIT $3"#;
pub(super) const CURATORS: &[&str] = &[
    "animedesk",
    "filmdesk",
    "gamedesk",
    "techdesk",
    "aidesk",
    "datacenterdesk",
    "policydesk",
    "chipdesk",
    "enterprisedesk",
    "telecomdesk",
    "roboticsdesk",
    "devicedesk",
    "builddesk",
    "oddsdesk",
    "motordesk",
    "sneakerdesk",
    "marketdesk",
    "sciencedesk",
    "healthdesk",
    "sportdesk",
    "musicdesk",
    "politicsdesk",
    "climatedesk",
    "econdesk",
    "citydesk",
    "consumerdesk",
    "agridesk",
    "fashiondesk",
    "womendesk",
    "luxurydesk",
    "defensedesk",
    "dropdesk",
    "drinksdesk",
    "fishingdesk",
    "showdesk",
    "artdesk",
    "japangamedesk",
    "pokemondesk",
    "boardgamedesk",
    "comicsdesk",
    "racingdesk",
    "snackdesk",
    "recorddesk",
    "taiwandesk",
    "chinadesk",
    "bankdesk",
    "traveldesk",
    "designdesk",
    "faithdesk",
    "fooddesk",
    "cyberdesk",
    "lawdesk",
    "retaildesk",
    "energydesk",
    "quakedesk",
];
pub(super) async fn run(db: &Client, tool: &str, v: &Value) -> Result<Value> {
    let num = |k: &str, default, lo, hi| v[k].as_i64().unwrap_or(default).clamp(lo, hi) as i32;
    let km = num("radiusKm", 50, 5, 500);
    match tool {
        "active_user_places" => {
            let days = num("days", 30, 1, 180);
            let places = rows(db, ACTIVE0, &[&days, &km]).await?;
            let count: i32 = db.query_one(ACTIVE1, &[&days]).await?.get(0);
            Ok(json!({"places":places,"activeUsersWithoutLocation":count}))
        }
        "traffic_places" => {
            let days = num("days", 14, 1, 90);
            let min = num("minViewers", 3, 3, 1000);
            let places = rows(db, TRAFFIC0, &[&days, &km, &min]).await?;
            let count: i32 = db.query_one(TRAFFIC1, &[&days]).await?.get(0);
            Ok(json!({"places":places,"viewersWithoutCity":count}))
        }
        "thin_pins" => {
            let excluded = v["exclude"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| i32::try_from(s.as_i64()?).ok())
                .collect::<Vec<i32>>();
            let limit = i64::from(num("limit", 20, 1, 100));
            let sql = format!(
                r#"SELECT (to_jsonb(x)-'total')||jsonb_build_object('oneSource',sources<$6,'short',"textLength"<$5),total FROM ({THIN0}) x"#
            );
            let mut pins = vec![];
            let mut waiting = 0;
            for r in db
                .query(
                    &sql,
                    &[
                        &CURATORS,
                        &num("skipDays", 14, 0, 365),
                        &limit,
                        &excluded,
                        &900_i32,
                        &3_i32,
                        &num("viewDays", 30, 1, 365),
                    ],
                )
                .await?
            {
                pins.push(r.get::<_, Value>(0));
                waiting = r.get::<_, i32>(1);
            }
            Ok(json!({"needs":{"textChars":900,"sources":3},"pins":pins,"waiting":waiting}))
        }
        "company_coverage" => {
            let mut names = vec![];
            for name in v["names"]
                .as_array()
                .ok_or("Missing names")?
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if !names.contains(&name) {
                    names.push(name)
                }
                if names.len() >= 150 {
                    break;
                }
            }
            let sql = format!(
                r#"WITH c AS ({COMPANY0})
 SELECT c.wanted,coalesce(c.companies,'[]'::json) AS companies,c.pins,c.future,c."next90",c."lastPosted",c."latestEvent",
 ARRAY(SELECT t.name::text FROM "PinTag" t JOIN "Pin" p ON p.id=t."pinId" AND p."utcDeletedDateTime" IS NULL
 WHERE t.kind='topic' AND p."companyId" IN(SELECT (value->>'id')::int FROM json_array_elements(c.companies))
 GROUP BY t.name HAVING count(DISTINCT p.id)*2>=c.pins ORDER BY count(DISTINCT p.id) DESC,t.name LIMIT 3) AS "commonTags"
 FROM c ORDER BY c."lastPosted" NULLS FIRST,c.pins,c.wanted"#
            );
            rows(db, &sql, &[&names]).await
        }
        _ => Err("Unknown coverage tool".into()),
    }
}

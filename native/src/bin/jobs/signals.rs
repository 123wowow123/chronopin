pub(super) const CATEGORY_COVERAGE0: &str = r#"
    SELECT "t"."name"::text AS "name", count(*)::int AS "total",
      count(*) FILTER (WHERE "p"."utcStartDateTime" > now())::int AS "future",
      count(*) FILTER (WHERE "p"."utcStartDateTime" > now() AND "p"."utcStartDateTime" <= now() + interval '90 days')::int AS "next90",
      count(*) FILTER (WHERE "p"."utcStartDateTime" > now() AND "p"."utcStartDateTime" <= now() + interval '365 days')::int AS "next365"
    FROM "PinTag" AS "t" JOIN "Pin" AS "p" ON "p"."id" = "t"."pinId" AND "p"."utcDeletedDateTime" IS NULL
    WHERE "t"."kind" = 'category'
    GROUP BY 1
"#;
pub(super) const CATEGORY_COVERAGE1: &str = r#"
    SELECT count(*)::int AS "live", count(*) FILTER (WHERE "utcStartDateTime" > now())::int AS "ahead" FROM "Pin" WHERE "utcDeletedDateTime" IS NULL
"#;
pub(super) const TRENDING_CATEGORIES0: &str = r#"
    WITH "v" AS (
      SELECT "t"."name"::text AS "name",
        count(*) FILTER (WHERE "pv"."day" > current_date - $1::int) AS "views",
        count(*) FILTER (WHERE "pv"."day" <= current_date - $1::int) AS "previousViews",
        count(DISTINCT "pv"."viewer") FILTER (WHERE "pv"."day" > current_date - $1::int) AS "viewers"
      FROM "PinView" AS "pv" JOIN "PinTag" AS "t" ON "t"."pinId" = "pv"."pinId" AND "t"."kind" = 'category'
      WHERE "pv"."day" > current_date - 2 * $1::int
      GROUP BY 1
    )
    SELECT "v"."name", "v"."views"::int, "v"."previousViews"::int, "v"."viewers"::int,
      (SELECT count(*)::int FROM "PinTag" AS "t" JOIN "Pin" AS "p" ON "p"."id" = "t"."pinId" AND "p"."utcDeletedDateTime" IS NULL
        WHERE "t"."kind" = 'category' AND "t"."name" = "v"."name" AND "p"."utcStartDateTime" > now()) AS "futurePins"
    FROM "v" WHERE "v"."views" > 0
    ORDER BY "v"."views" DESC, "v"."viewers" DESC
    LIMIT 25
"#;
pub(super) const MOST_VIEWED_PINS0: &str = r#"
    SELECT "p"."id", "p"."title", count(*)::int AS "views", "p"."utcStartDateTime"
    FROM "PinView" AS "pv" JOIN "Pin" AS "p" ON "p"."id" = "pv"."pinId" AND "p"."utcDeletedDateTime" IS NULL
    WHERE "pv"."day" > current_date - $1::int
    GROUP BY "p"."id"
    ORDER BY 3 DESC, "p"."id" DESC
    LIMIT $2
"#;
pub(super) const RECENT_COMMENTS0: &str = r#"
    SELECT "c"."pinId", "p"."title" AS "pinTitle", left("c"."text", 600) AS "text", "c"."sentiment", "c"."utcCreatedDateTime" AS "at"
    FROM "Comment" AS "c" JOIN "Pin" AS "p" ON "p"."id" = "c"."pinId" AND "p"."utcDeletedDateTime" IS NULL
    WHERE "c"."utcDeletedDateTime" IS NULL AND "c"."utcCreatedDateTime" > now() - make_interval(days => $1)
    ORDER BY "c"."utcCreatedDateTime" DESC
    LIMIT $2
"#;
pub(super) const PINS_THIS_WEEK0: &str = r#"
    SELECT "p"."id", "p"."title", "p"."utcStartDateTime", "p"."utcEndDateTime", "p"."dateConfidence", "p"."sourceUrl",
      COALESCE("p"."utcUpdatedDateTime", "p"."utcCreatedDateTime") AS "lastChanged", "u"."userName" AS "author",
      (SELECT count(*)::int FROM "PinReference" AS "r" WHERE "r"."pinId" = "p"."id") AS "references",
      (SELECT count(*)::int FROM "PinMedium" AS "pm" WHERE "pm"."pinId" = "p"."id" AND "pm"."utcDeletedDateTime" IS NULL) AS "media",
      "p"."address" IS NOT NULL AS "hasPlace"
    FROM "Pin" AS "p" LEFT JOIN "User" AS "u" ON "u"."id" = "p"."userId"
    WHERE "p"."utcDeletedDateTime" IS NULL
      AND "p"."utcStartDateTime" < now() + interval '7 days'
      AND COALESCE("p"."utcEndDateTime", "p"."utcStartDateTime") > now() - interval '1 day'
    ORDER BY 9, 10, "p"."utcStartDateTime"
    LIMIT $1
"#;
pub(super) const SOFT_DATED_SOON0: &str = r#"
    SELECT "id", "title", "utcStartDateTime", "dateConfidence", "sourceUrl" FROM "Pin"
    WHERE "utcDeletedDateTime" IS NULL AND "dateConfidence" IN ('estimated', 'unknown', 'delayed')
      AND "utcStartDateTime" BETWEEN now() AND now() + make_interval(days => $1)
    ORDER BY "utcStartDateTime" LIMIT $2
"#;
pub(super) const PINS_CHANGED_SINCE0: &str = r#"
    SELECT "id", "title", "utcStartDateTime", COALESCE("utcUpdatedDateTime", "utcCreatedDateTime") AS "changed"
    FROM "Pin" WHERE "utcDeletedDateTime" IS NULL AND COALESCE("utcUpdatedDateTime", "utcCreatedDateTime") > $1
    ORDER BY 4 DESC LIMIT $2
"#;
pub(super) const TAGGED_PINS0: &str = r#"
    SELECT count(DISTINCT "p"."id")::int AS "total",
      count(DISTINCT "p"."id") FILTER (WHERE "p"."utcStartDateTime" > now())::int AS "future"
    FROM "PinTag" AS "t" JOIN "Pin" AS "p" ON "p"."id" = "t"."pinId" AND "p"."utcDeletedDateTime" IS NULL
    WHERE lower("t"."name") = lower($1)
"#;
pub(super) const TAGGED_PINS1: &str = r#"
    SELECT DISTINCT ON ("p"."utcStartDateTime", "p"."id") "p"."id", "p"."title", "p"."utcStartDateTime", "p"."dateConfidence",
      "c"."name" AS "company", "p"."sourceUrl", "p"."parentId", "u"."userName" AS "author"
    FROM "PinTag" AS "t"
      JOIN "Pin" AS "p" ON "p"."id" = "t"."pinId" AND "p"."utcDeletedDateTime" IS NULL
      LEFT JOIN "Company" AS "c" ON "c"."id" = "p"."companyId"
      LEFT JOIN "User" AS "u" ON "u"."id" = "p"."userId"
    WHERE lower("t"."name") = lower($1)
    ORDER BY "p"."utcStartDateTime" DESC, "p"."id" DESC
    LIMIT $2
"#;
pub(super) const CATEGORIES: &[&str] = &[
    "Electronics",
    "Software",
    "Cybersecurity",
    "AI",
    "Computing",
    "Semiconductors",
    "Telecom",
    "Gaming",
    "Tabletop",
    "Anime",
    "Manga",
    "Comics",
    "Movie",
    "TV",
    "Music",
    "Audio",
    "Art",
    "Literature",
    "Award",
    "Conference",
    "Festival",
    "Sports",
    "Science",
    "Astronomy",
    "Space",
    "Marine",
    "Climate",
    "Weather",
    "Disaster",
    "Geopolitics",
    "Defense",
    "Elections",
    "Economy",
    "Finance",
    "Business",
    "Demographics",
    "Education",
    "Religion",
    "Robotics",
    "Health",
    "Food",
    "Fashion",
    "Futurism",
    "Infrastructure",
    "Transport",
    "Travel",
    "Architecture",
    "Property",
    "Aerospace",
    "Automotive",
    "Energy",
    "Mining",
    "Retail",
    "Labour",
    "Crypto",
    "Policy",
    "Law",
    "Crime",
    "Justice",
];

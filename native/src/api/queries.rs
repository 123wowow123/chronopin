// Public projections only. Never select entire tables or use request-supplied names.
pub(crate) const RESOURCES: &[(&str, &str)] = &[
    (
        "aircraft-performance",
        r#"SELECT "range"::float8 AS "range", "capacity"::float8 AS "capacity", "efficiency"::float8 AS "efficiency", "speed"::float8 AS "speed", "runway"::float8 AS "runway", "comfort"::float8 AS "comfort", "reviews", "source", "basis", "sourceUrl", "rubricYear", "checkedAt" FROM "PinAircraftPerf" WHERE "pinId" = $1"#,
    ),
    (
        "candidates",
        r#"SELECT c."category", c."rank", c."name", c."artist", c."odds", c."oddsLabel", c."sourceUrl", c."previewUrl", c."asOf",
            c."workPinId", w."title" AS "workTitle", pic."thumbName", pic."originalUrl" AS "thumbOriginalUrl"
     FROM "PinCandidate" c
     LEFT JOIN "Pin" w ON w."id" = c."workPinId" AND w."utcDeletedDateTime" IS NULL
     -- The work's first image (its cover or photo), else its first medium.
     LEFT JOIN LATERAL (
       SELECT m."thumbName", CASE WHEN m."type" = '1' THEN m."originalUrl" END AS "originalUrl"
       FROM "PinMedium" pm JOIN "Medium" m ON m."id" = pm."mediumId"
       WHERE pm."pinId" = c."workPinId" AND pm."utcDeletedDateTime" IS NULL
       ORDER BY m."type" = '1' DESC, pm."weight" DESC, pm."id"
       LIMIT 1
     ) pic ON true
     WHERE c."pinId" = $1
     ORDER BY c."category", c."rank""#,
    ),
    (
        "car-performance",
        r#"SELECT "range"::float8 AS "range", "charging"::float8 AS "charging", "acceleration"::float8 AS "acceleration", "assistance"::float8 AS "assistance", "space"::float8 AS "space", "value"::float8 AS "value", "kidsFriendly"::float8 AS "kidsFriendly", "reviews", "source", "basis", "sourceUrl", "rubricYear", "checkedAt" FROM "PinCarPerf" WHERE "pinId" = $1"#,
    ),
    (
        "competitors",
        r#"SELECT c."rank", c."name", c."maker", c."summary", c."sourceUrl",
            c."competitorPinId", w."title" AS "competitorTitle", pic."thumbName", pic."originalUrl" AS "thumbOriginalUrl",
            cp."imageUrl" AS "pictureUrl", cp."pageUrl" AS "picturePageUrl"
     FROM "PinCompetitor" c
     LEFT JOIN "Pin" w ON w."id" = c."competitorPinId" AND w."utcDeletedDateTime" IS NULL
     -- The rival's first image, else its first medium.
     LEFT JOIN LATERAL (
       SELECT m."thumbName", CASE WHEN m."type" = '1' THEN m."originalUrl" END AS "originalUrl"
       FROM "PinMedium" pm JOIN "Medium" m ON m."id" = pm."mediumId"
       WHERE pm."pinId" = c."competitorPinId" AND pm."utcDeletedDateTime" IS NULL
       ORDER BY m."type" = '1' DESC, pm."weight" DESC, pm."id"
       LIMIT 1
     ) pic ON true
     -- For a rival with no pin, or one whose pin has no picture.
     LEFT JOIN "CompetitorPicture" cp ON cp."key" = lower(trim(c."name"))
     WHERE c."pinId" = $1
     ORDER BY c."rank""#,
    ),
    (
        "critic-reviews",
        r#"SELECT "reviews", "source", "basis", "sourceUrl", "checkedAt" FROM "PinCriticReview" WHERE "pinId" = $1"#,
    ),
    (
        "dam",
        r#"SELECT "heightFt", "crestLengthFt", "storageAcreFt", "addedStorageAcreFt", "capacityMw", "damType", "river", "owner", "state", "scope", "basis", "sourceUrl", "note", "checkedAt" FROM "PinDam" WHERE "pinId" = $1"#,
    ),
    (
        "datacenter",
        r#"SELECT "waterGallonsPerDay", "waterBasis", "chips", "chipModel", "h100Equivalents",
            "acres", "sqft", "buildings", "generators", "cooling", "powerSource",
            "sourceUrl", "note", "checkedAt"
     FROM "PinDatacenter" WHERE "pinId" = $1"#,
    ),
    (
        "dining",
        r#"SELECT "food"::float8 AS "food", "service"::float8 AS "service", "ambience"::float8 AS "ambience", "value"::float8 AS "value", "acclaim"::float8 AS "acclaim", "reviews", "source", "basis", "sourceUrl", "checkedAt" FROM "PinDining" WHERE "pinId" = $1"#,
    ),
    (
        "energy",
        r#"SELECT "gwh", "basis", "sourceUrl", "note", "checkedAt" FROM "PinEnergy" WHERE "pinId" = $1"#,
    ),
    (
        "event-info",
        r#"SELECT "performers", "ticketUrl", "lowPrice", "highPrice", "priceCurrency", "tiers", "itinerary", "availability", "onSaleDate", "source", "sourceUrl", "checkedAt" FROM "PinEventInfo" WHERE "pinId" = $1"#,
    ),
    (
        "factory",
        r#"SELECT "profile", "checkedAt" FROM "PinFactory" WHERE "pinId" = $1"#,
    ),
    (
        "forecast",
        r#"SELECT "outcome", "probability", "marketProbability", "reasoning", "evidence", "outcomes", "checkedAt" FROM "PinForecast" WHERE "pinId" = $1"#,
    ),
    (
        "game-info",
        r#"SELECT "maturityBoard", "maturityRating", "descriptors", "platforms", "source", "sourceUrl", "checkedAt" FROM "PinGameInfo" WHERE "pinId" = $1"#,
    ),
    (
        "game-performance",
        r#"SELECT "gameplay"::float8 AS "gameplay", "story"::float8 AS "story", "visuals"::float8 AS "visuals", "audio"::float8 AS "audio", "content"::float8 AS "content", "polish"::float8 AS "polish", "acclaim"::float8 AS "acclaim", "source", "basis", "sourceUrl", "rubricYear", "checkedAt" FROM "PinGamePerf" WHERE "pinId" = $1"#,
    ),
    (
        "gas-car-performance",
        r#"SELECT "power"::float8 AS "power", "acceleration"::float8 AS "acceleration", "economy"::float8 AS "economy", "handling"::float8 AS "handling", "space"::float8 AS "space", "value"::float8 AS "value", "kidsFriendly"::float8 AS "kidsFriendly", "reviews", "source", "basis", "sourceUrl", "rubricYear", "checkedAt" FROM "PinGasCarPerf" WHERE "pinId" = $1"#,
    ),
    (
        "hotel",
        r#"SELECT "rooms"::float8 AS "rooms", "service"::float8 AS "service", "location"::float8 AS "location", "cleanliness"::float8 AS "cleanliness", "value"::float8 AS "value", "acclaim"::float8 AS "acclaim", "reviews", "source", "basis", "sourceUrl", "checkedAt" FROM "PinHotel" WHERE "pinId" = $1"#,
    ),
    (
        "llm-performance",
        r#"SELECT "reasoning"::float8 AS "reasoning", "coding"::float8 AS "coding", "context"::float8 AS "context", "price"::float8 AS "price", "speed"::float8 AS "speed", "modalities"::float8 AS "modalities", "reviews", "source", "basis", "sourceUrl", "rubricYear", "checkedAt" FROM "PinLlmPerf" WHERE "pinId" = $1"#,
    ),
    (
        "market-impact",
        r#"SELECT "weight"::integer AS "weight", "reason", "assets" FROM "PinMarketImpact" WHERE "pinId" = $1"#,
    ),
    (
        "model-training",
        r#"SELECT t."parametersBillions", t."trainingComputeFlop", t."trainingHardware", t."trainingDays", t."datasetSize", t."datasetUnit",
            t."basis", t."sourceUrl", t."note", t."checkedAt", t."hardwarePinId", h."title" AS "hardwareTitle"
     FROM "PinModelTraining" t LEFT JOIN "Pin" h ON h."id" = t."hardwarePinId" AND h."utcDeletedDateTime" IS NULL
     WHERE t."pinId" = $1"#,
    ),
    (
        "outcome-photos",
        r#"SELECT "label", "person", "kind", "imageUrl", "imageSource", "authorName", "authorUrl" FROM "PinOutcomePhoto" WHERE "pinId" = $1"#,
    ),
    (
        "performance",
        r#"SELECT "charts", "tables", "checkedAt" FROM "PinPerf" WHERE "pinId" = $1"#,
    ),
    (
        "power",
        r#"SELECT "megawatts", "kind", "source", "sourceUrl", "note", "checkedAt" FROM "PinPower" WHERE "pinId" = $1"#,
    ),
    (
        "pro-tips",
        r#"SELECT "id", "tip", "sourceUrl" FROM "PinProTip" WHERE "pinId" = $1 ORDER BY "position", "id" LIMIT 6"#,
    ),
    (
        "project",
        r#"SELECT "units", "affordableUnits", "rooms", "seats", "beds", "stories", "sqft", "acres", "parking", "parkAcres", "source", "basis", "sourceUrl", "note", "checkedAt" FROM "PinProject" WHERE "pinId" = $1"#,
    ),
    (
        "purpose",
        r#"SELECT "problem", "solution", "beneficiaries", "sourceUrl", "checkedAt" FROM "PinPurpose" WHERE "pinId" = $1"#,
    ),
    (
        "sales",
        r#"SELECT "id", "metric", "value", "currency", "asOf", "period", "scope", "sourceUrl", "quote"
     FROM "PinSales" WHERE "pinId" = $1 ORDER BY "asOf" DESC NULLS LAST, "id""#,
    ),
    (
        "site-shape",
        r#"SELECT "geojson", "source", "sourceUrl" FROM "PinSiteShape" WHERE "pinId" = $1"#,
    ),
    (
        "taste",
        r#"SELECT "aroma"::float8 AS "aroma", "bitterness"::float8 AS "bitterness", "sweetness"::float8 AS "sweetness", "astringency"::float8 AS "astringency", "umami"::float8 AS "umami", "pungent"::float8 AS "pungent", "coolness"::float8 AS "coolness", "abv"::float8 AS "abv", "abvSourceUrl", "reviews", "source", "basis", "sourceUrl", "checkedAt" FROM "PinTaste" WHERE "pinId" = $1"#,
    ),
    (
        "video-performance",
        r#"SELECT "resolution"::float8 AS "resolution", "duration"::float8 AS "duration", "audio"::float8 AS "audio", "control"::float8 AS "control", "speed"::float8 AS "speed", "realism"::float8 AS "realism", "reviews", "source", "basis", "sourceUrl", "rubricYear", "checkedAt" FROM "PinVideoPerf" WHERE "pinId" = $1"#,
    ),
];

// Explicit projections for profiles and reader content.
pub(super) const PEOPLE: &str = r#"SELECT "id", "name", "slug", "role", "office", "jurisdiction", "party", "photoUrl", "leftOfficeDate"::text AS "leftOfficeDate", "deathDate"::text AS "deathDate" FROM "Person""#;
pub(super) const PROFILE: &str = r#"SELECT "id", "name", "slug", "role", "office", "jurisdiction", "party", "photoUrl", "leftOfficeDate"::text AS "leftOfficeDate", "deathDate"::text AS "deathDate", "politics", "politicsSourceUrl", "inOfficeSince"::text AS "inOfficeSince", "birthDate"::text AS "birthDate",
  "religion", "religionSourceUrl", "weightKg"::float8 AS "weightKg", "weightAsOf"::text AS "weightAsOf", "weightSourceUrl",
  "health", "healthAsOf"::text AS "healthAsOf", "healthSourceUrl", "description", "photoCredit", "wikiUrl", "websiteUrl", "bioguideId", "mattersCheckedDate"::text AS "mattersCheckedDate",
  "educationLevel"::float8 AS "educationLevel", "educationNote", "educationSourceUrl" FROM "Person" WHERE "id" = $1"#;
pub(super) const EARNINGS: &str = r#"SELECT "year", "kind", "label", "amount", "amountLow", "amountHigh", "currency", "sourceUrl", "note"
         FROM "PersonEarning" WHERE "personId" = $1 ORDER BY "year" DESC, "id""#;
pub(super) const CONTRIBUTIONS: &str = r#"SELECT "kind", "title", "summary", "role", "date"::text AS "date", "reference", "importance", "sourceUrl",
                CASE WHEN "impactScores" IS NULL THEN NULL ELSE jsonb_build_object(
                  'scores', "impactScores", 'confidence', "impactConfidence", 'contested', "impactContested",
                  'basis', "impactBasis", 'evidenceUrl', "impactEvidenceUrl", 'assessedDate', "impactAssessedDate"::text) END AS "impact"
         FROM "PersonContribution" WHERE "personId" = $1 ORDER BY "id""#;
pub(super) const PROPERTIES: &str = r#"SELECT "name", "kind", "location", "valueLow", "valueHigh", "currency", "acquiredYear", "asOf"::text AS "asOf", "sourceUrl", "note"
         FROM "PersonProperty" WHERE "personId" = $1 ORDER BY "id""#;
pub(super) const TRIPS: &str = r#"SELECT "destination", "kind", "startDate"::text AS "startDate", "endDate"::text AS "endDate", "sourceUrl", "note"
         FROM "PersonTrip" WHERE "personId" = $1 ORDER BY "startDate" DESC, "id""#;
pub(super) const MATTERS: &str = r#"SELECT "kind", "title", "summary", "status", "authority", "filedDate"::text AS "filedDate", "resolvedDate"::text AS "resolvedDate", "penalty", "sourceUrl", "asOf"::text AS "asOf"
         FROM "PersonMatter" WHERE "personId" = $1 ORDER BY "id""#;
pub(super) const PHASES: &str = r#"SELECT "origin", "label", "startYear", "endYear", "summary", "axes" FROM "PersonPhase"
         WHERE "personId" = $1 ORDER BY "origin" DESC, "startYear" NULLS LAST, "id""#;
pub(super) const RESEARCH_NOTES: &str = r#"SELECT "topic", "coverage", "checkedDate"::text AS "checkedDate", "note", "unciteable"
         FROM "PersonResearchNote" WHERE "personId" = $1 ORDER BY "topic""#;
pub(crate) const CYCLES: &str = r#"SELECT "cycle", "fecCandidateId", "office", "state", "district", "status", "party", "receipts"::float8 AS "receipts", "disbursements"::float8 AS "disbursements", "cashOnHand"::float8 AS "cashOnHand", "individual"::float8 AS "individual", "pac"::float8 AS "pac", "partyCommittee"::float8 AS "partyCommittee", "selfFunded"::float8 AS "selfFunded", "debts"::float8 AS "debts", "votePct"::float8 AS "votePct",
                "coverageEnd"::text AS "coverageEnd", "sourceUrl"
         FROM "PersonCampaign" WHERE "personId" = $1 ORDER BY "cycle" DESC"#;
pub(crate) const RIVALS: &str = r#"SELECT "cycle", "fecCandidateId", "name", "party", "status", "receipts"::float8 AS "receipts", "disbursements"::float8 AS "disbursements", "cashOnHand"::float8 AS "cashOnHand", "votePct"::float8 AS "votePct", "general", "sourceUrl"
         FROM "PersonCampaignRival" WHERE "personId" = $1 ORDER BY "votePct" DESC NULLS LAST, "receipts" DESC NULLS LAST"#;
pub(crate) const PACS: &str = r#"SELECT "cycle", "committeeId", "name", "amount"::float8 AS "amount", "count", "sourceUrl" FROM "PersonCampaignPac" WHERE "personId" = $1 ORDER BY "amount" DESC"#;
pub(crate) const TRADES: &str = r#"SELECT "id", "chamber", "filingId", "owner", "asset", "ticker", "assetType", "txType", "txDate"::text AS "txDate",
  "notifiedDate"::text AS "notifiedDate", "filedDate"::text AS "filedDate", "amountLow"::float8 AS "amountLow", "amountHigh"::float8 AS "amountHigh", "note", "sourceUrl", COALESCE((SELECT jsonb_agg(DISTINCT jsonb_build_object('committee', pc."name", 'sector', x."sector", 'strong', cardinality(pc."sectors") <= 2))
  FROM (SELECT COALESCE((SELECT ts."sector" FROM "TickerSector" ts WHERE ts."ticker" = "PersonTrade"."ticker"), "PersonTrade"."sector") AS "sector") x
  JOIN "PersonCommittee" pc ON x."sector" = ANY (pc."sectors")
  WHERE pc."personId" = "PersonTrade"."personId"), '[]'::jsonb) AS "conflicts" FROM "PersonTrade" WHERE "personId" = $1 ORDER BY "txDate" DESC, "id" DESC LIMIT $2 OFFSET $3"#;
pub(super) const PARENTS: &str = r#"WITH RECURSIVE "up" AS (
         SELECT p."id", p."name", p."logoUrl", p."wikiUrl", p."parentCompanyId", 1 AS "depth"
         FROM "Company" c JOIN "Company" p ON p."id" = c."parentCompanyId" WHERE c."id" = $1
         UNION ALL
         SELECT p."id", p."name", p."logoUrl", p."wikiUrl", p."parentCompanyId", "up"."depth" + 1
         FROM "up" JOIN "Company" p ON p."id" = "up"."parentCompanyId" WHERE "up"."depth" < 5
       ) SELECT "id", "name", "logoUrl", "wikiUrl" FROM "up" ORDER BY "depth""#;
pub(super) const EXECUTIVES: &str = r#"SELECT "name", "title", "salary", "totalCompensation", "bonus", "stockAwards", "optionAwards", "incentivePay", "pensionChange", "otherCompensation", "currency", "fiscalYear", "sourceUrl", "estimated", "estimateNote", "payHistory"
       FROM "CompanyExecutive" WHERE "companyId" = $1 ORDER BY "rank", "id""#;
pub(crate) const REVIEWS: &str = r#"SELECT "r"."id", "r"."pinId", "r"."userId", "u"."userName", "u"."pictureUrl", "r"."stars", "r"."comment",
         COALESCE((SELECT jsonb_agg(jsonb_build_object('id', p."id", 'blobName', p."blobName", 'width', p."width", 'height', p."height", 'caption', p."caption", 'hidden', p."status" = 'hidden') ORDER BY p."id")
           FROM "PinPhoto" p WHERE p."reviewId" = "r"."id" AND p."utcDeletedDateTime" IS NULL
             AND (p."status" = 'visible' OR "r"."userId" = $2)), '[]'::jsonb) AS "photos",
         ("r"."userId" = $2) AS "mine", "r"."utcCreatedDateTime", "r"."utcUpdatedDateTime"
    FROM "PinReview" "r"
    JOIN "User" "u" ON "u"."id" = "r"."userId" AND "u"."utcDeletedDateTime" IS NULL
        WHERE "r"."pinId" = $1 AND "r"."menuItem" = $3 AND "r"."utcDeletedDateTime" IS NULL
        ORDER BY ("r"."userId" = $2) DESC, "r"."utcUpdatedDateTime" DESC
        LIMIT 100"#;
pub(crate) const PHOTOS: &str = r#"SELECT "p"."id", "p"."pinId", "p"."blobName", "p"."width", "p"."height", "p"."caption", "p"."stars", "p"."tags",
         "p"."utcCreatedDateTime", "p"."userId", "u"."userName",
         ("p"."userId" = $2) AS "mine",
         EXISTS (SELECT 1 FROM "PinPhotoFlag" "f" WHERE "f"."photoId" = "p"."id" AND "f"."userId" = $2) AS "flagged",
         ("p"."status" = 'hidden') AS "hidden",
         (SELECT count(*)::integer FROM "PinPhoto" "o"
           WHERE "o"."userId" = "p"."userId" AND "o"."utcDeletedDateTime" IS NULL AND "o"."status" = 'visible') AS "userPhotoCount",
         COALESCE((SELECT json_object_agg("reaction", "n") FROM (
            SELECT "reaction", count(*)::integer AS "n" FROM "PinPhotoReaction" WHERE "photoId" = "p"."id" GROUP BY "reaction") AS "byKind"), '{}'::json) AS "reactions",
         (SELECT "reaction" FROM "PinPhotoReaction" WHERE "photoId" = "p"."id" AND "userId" = $2) AS "myReaction"
    FROM "PinPhoto" "p"
    JOIN "User" "u" ON "u"."id" = "p"."userId"
        WHERE "p"."pinId" = $1 AND "p"."utcDeletedDateTime" IS NULL
          AND ("p"."status" = 'visible' OR "p"."userId" = $2)
        ORDER BY "p"."utcCreatedDateTime" DESC, "p"."id" DESC
        LIMIT 100"#;
pub(crate) const COMMENTS: &str = r#"SELECT "Comment"."id", "Comment"."userId", "Comment"."pinId", "Comment"."parentCommentId",
           "Comment"."utcCreatedDateTime", "Comment"."utcUpdatedDateTime",
           COALESCE("open"."n", 0) >= $3 AS "hidden",
           CASE WHEN COALESCE("open"."n", 0) >= $3 THEN '' ELSE "Comment"."text" END AS "text",
           CASE WHEN COALESCE("open"."n", 0) >= $3 THEN NULL ELSE "Comment"."sentiment" END AS "sentiment",
           COALESCE("counts"."reactions", '{}'::json) AS "reactions",
           "mine"."reaction" AS "myReaction",
           "User"."userName" AS "userName", "User"."pictureUrl" AS "userPictureUrl"
    FROM "Comment"
      LEFT JOIN "User" ON "Comment"."userId" = "User"."id"
      LEFT JOIN (
        SELECT "commentId", json_object_agg("reaction", "n") AS "reactions"
        FROM (SELECT "commentId", "reaction", COUNT(*)::integer AS "n" FROM "CommentReaction" GROUP BY "commentId", "reaction") AS "byKind"
        GROUP BY "commentId"
      ) AS "counts" ON "counts"."commentId" = "Comment"."id"
      LEFT JOIN "CommentReaction" AS "mine" ON "mine"."commentId" = "Comment"."id" AND "mine"."userId" = $2
      LEFT JOIN (
        SELECT "commentId", COUNT(*)::integer AS "n" FROM "CommentReport" WHERE "utcDismissedDateTime" IS NULL GROUP BY "commentId"
      ) AS "open" ON "open"."commentId" = "Comment"."id"
    WHERE "Comment"."pinId" = $1 AND "Comment"."utcDeletedDateTime" IS NULL
      AND ($2::integer IS NULL OR NOT EXISTS (SELECT 1 FROM "UserBlock" WHERE ("blockerId" = $2::integer AND "blockedId" = "Comment"."userId") OR ("blockerId" = "Comment"."userId" AND "blockedId" = $2::integer)))
    ORDER BY "Comment"."utcCreatedDateTime" ASC, "Comment"."id" ASC"#;

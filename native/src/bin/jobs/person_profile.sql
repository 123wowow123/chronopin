SELECT to_jsonb(person) || jsonb_build_object(
    'earnings', ARRAY(SELECT to_jsonb(x) FROM (SELECT "year", "kind", "label", "amount", "amountLow", "amountHigh", "currency", "sourceUrl", "note"
         FROM "PersonEarning" WHERE "personId" = $1 ORDER BY "year" DESC, "id") x),
    'contributions', ARRAY(SELECT to_jsonb(x) FROM (SELECT "kind", "title", "summary", "role", "date"::text AS "date", "reference", "importance", "sourceUrl",
                CASE WHEN "impactScores" IS NULL THEN NULL ELSE jsonb_build_object(
                  'scores', "impactScores", 'confidence', "impactConfidence", 'contested', "impactContested",
                  'basis', "impactBasis", 'evidenceUrl', "impactEvidenceUrl", 'assessedDate', "impactAssessedDate"::text) END AS "impact"
         FROM "PersonContribution" WHERE "personId" = $1 ORDER BY "id") x),
    'properties', ARRAY(SELECT to_jsonb(x) FROM (SELECT "name", "kind", "location", "valueLow", "valueHigh", "currency", "acquiredYear", "asOf"::text AS "asOf", "sourceUrl", "note"
         FROM "PersonProperty" WHERE "personId" = $1 ORDER BY "id") x),
    'trips', ARRAY(SELECT to_jsonb(x) FROM (SELECT "destination", "kind", "startDate"::text AS "startDate", "endDate"::text AS "endDate", "sourceUrl", "note"
         FROM "PersonTrip" WHERE "personId" = $1 ORDER BY "startDate" DESC, "id") x),
    'matters', ARRAY(SELECT to_jsonb(x) FROM (SELECT "kind", "title", "summary", "status", "authority", "filedDate"::text AS "filedDate", "resolvedDate"::text AS "resolvedDate", "penalty", "sourceUrl", "asOf"::text AS "asOf"
         FROM "PersonMatter" WHERE "personId" = $1 ORDER BY "id") x),
    'phases', ARRAY(SELECT to_jsonb(x) FROM (SELECT "origin", "label", "startYear", "endYear", "summary", "axes" FROM "PersonPhase"
         WHERE "personId" = $1 ORDER BY "origin" DESC, "startYear" NULLS LAST, "id") x),
    'researchNotes', ARRAY(SELECT to_jsonb(x) FROM (SELECT "topic", "coverage", "checkedDate"::text AS "checkedDate", "note", "unciteable"
         FROM "PersonResearchNote" WHERE "personId" = $1 ORDER BY "topic") x)
) FROM (SELECT "id", "name", "slug", "role", "office", "jurisdiction", "party", "photoUrl", "leftOfficeDate"::text AS "leftOfficeDate", "deathDate"::text AS "deathDate", "politics", "politicsSourceUrl", "inOfficeSince"::text AS "inOfficeSince", "birthDate"::text AS "birthDate",
  "religion", "religionSourceUrl", "weightKg"::float8 AS "weightKg", "weightAsOf"::text AS "weightAsOf", "weightSourceUrl",
  "health", "healthAsOf"::text AS "healthAsOf", "healthSourceUrl", "description", "photoCredit", "wikiUrl", "websiteUrl", "bioguideId", "mattersCheckedDate"::text AS "mattersCheckedDate",
  "educationLevel"::float8 AS "educationLevel", "educationNote", "educationSourceUrl" FROM "Person" WHERE id=$1) person

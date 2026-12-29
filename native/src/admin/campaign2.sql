INSERT INTO "PersonCampaignPac" ("personId", "cycle", "committeeId", "name", "amount", "count", "sourceUrl")
SELECT "personId", "cycle", "committeeId", "name", "amount", "count", "sourceUrl" FROM jsonb_populate_record(NULL::"PersonCampaignPac",$1) ON CONFLICT DO NOTHING

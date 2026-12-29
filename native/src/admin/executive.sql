INSERT INTO "CompanyExecutive" ("companyId", "name", "title", "rank", "salary", "totalCompensation", "currency", "fiscalYear", "sourceUrl", "origin", "bonus", "stockAwards", "optionAwards", "incentivePay", "pensionChange", "otherCompensation", "estimated", "estimateNote", "payHistory")
 SELECT "companyId", "name", "title", "rank", "salary", "totalCompensation", "currency", "fiscalYear", "sourceUrl", "origin", "bonus", "stockAwards", "optionAwards", "incentivePay", "pensionChange", "otherCompensation", "estimated", "estimateNote", "payHistory" FROM jsonb_populate_record(NULL::"CompanyExecutive",$1)
 ON CONFLICT ("companyId", "name") DO UPDATE SET
         "title" = EXCLUDED."title", "rank" = EXCLUDED."rank",
         "salary" = COALESCE(EXCLUDED."salary", "CompanyExecutive"."salary"),
         "totalCompensation" = COALESCE(EXCLUDED."totalCompensation", "CompanyExecutive"."totalCompensation"),
         "bonus" = COALESCE(EXCLUDED."bonus", "CompanyExecutive"."bonus"),
         "stockAwards" = COALESCE(EXCLUDED."stockAwards", "CompanyExecutive"."stockAwards"),
         "optionAwards" = COALESCE(EXCLUDED."optionAwards", "CompanyExecutive"."optionAwards"),
         "incentivePay" = COALESCE(EXCLUDED."incentivePay", "CompanyExecutive"."incentivePay"),
         "pensionChange" = COALESCE(EXCLUDED."pensionChange", "CompanyExecutive"."pensionChange"),
         "otherCompensation" = COALESCE(EXCLUDED."otherCompensation", "CompanyExecutive"."otherCompensation"),
         "estimated" = EXCLUDED."estimated", "estimateNote" = EXCLUDED."estimateNote",
         "payHistory" = COALESCE(EXCLUDED."payHistory", "CompanyExecutive"."payHistory"),
         "currency" = EXCLUDED."currency",
         "fiscalYear" = COALESCE(EXCLUDED."fiscalYear", "CompanyExecutive"."fiscalYear"),
         "sourceUrl" = COALESCE(EXCLUDED."sourceUrl", "CompanyExecutive"."sourceUrl"),
         "origin" = EXCLUDED."origin", "utcUpdatedDateTime" = now()

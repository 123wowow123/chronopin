INSERT INTO "ProductPicture" ("companyId", "product", "pictureUrl", "source", "pageUrl", "utcCheckedDateTime")
    VALUES ($1, $2::text::citext, $3, $4, $5, now())
    ON CONFLICT ("companyId", "product") DO UPDATE SET
      "pictureUrl" = EXCLUDED."pictureUrl", "source" = EXCLUDED."source", "pageUrl" = EXCLUDED."pageUrl",
      "utcCheckedDateTime" = EXCLUDED."utcCheckedDateTime"

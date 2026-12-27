-- Rewrite legacy Azure Blob Storage thumbnail URLs to the Cloudflare R2 CDN
-- (https://img.chronopin.com/thumb/) across all stored image columns and
-- restaurant JSONB profiles. All objects in the Azure `thumb` container have
-- been mirrored to R2 `chronopin-thumb`.

UPDATE "Medium"
SET "thumbName" = replace("thumbName", 'https://chronopin.blob.core.windows.net/thumb/', 'https://img.chronopin.com/thumb/')
WHERE "thumbName" LIKE 'https://chronopin.blob.core.windows.net/thumb/%';

UPDATE "Medium"
SET "originalUrl" = replace("originalUrl", 'https://chronopin.blob.core.windows.net/thumb/', 'https://img.chronopin.com/thumb/')
WHERE "originalUrl" LIKE 'https://chronopin.blob.core.windows.net/thumb/%';

UPDATE "CompetitorPicture"
SET "imageUrl" = replace("imageUrl", 'https://chronopin.blob.core.windows.net/thumb/', 'https://img.chronopin.com/thumb/')
WHERE "imageUrl" LIKE 'https://chronopin.blob.core.windows.net/thumb/%';

UPDATE "PinOutcomePhoto"
SET "imageUrl" = replace("imageUrl", 'https://chronopin.blob.core.windows.net/thumb/', 'https://img.chronopin.com/thumb/')
WHERE "imageUrl" LIKE 'https://chronopin.blob.core.windows.net/thumb/%';

UPDATE "Person"
SET "photoUrl" = replace("photoUrl", 'https://chronopin.blob.core.windows.net/thumb/', 'https://img.chronopin.com/thumb/')
WHERE "photoUrl" LIKE 'https://chronopin.blob.core.windows.net/thumb/%';

UPDATE "Company"
SET "logoUrl" = replace("logoUrl", 'https://chronopin.blob.core.windows.net/thumb/', 'https://img.chronopin.com/thumb/')
WHERE "logoUrl" LIKE 'https://chronopin.blob.core.windows.net/thumb/%';

UPDATE "Pin"
SET "description" = replace("description", 'https://chronopin.blob.core.windows.net/thumb/', 'https://img.chronopin.com/thumb/')
WHERE "description" LIKE '%https://chronopin.blob.core.windows.net/thumb/%';

UPDATE "Pin"
SET "longFormSummary" = replace("longFormSummary", 'https://chronopin.blob.core.windows.net/thumb/', 'https://img.chronopin.com/thumb/')
WHERE "longFormSummary" LIKE '%https://chronopin.blob.core.windows.net/thumb/%';

UPDATE "PinTranslation"
SET "description" = replace("description", 'https://chronopin.blob.core.windows.net/thumb/', 'https://img.chronopin.com/thumb/')
WHERE "description" LIKE '%https://chronopin.blob.core.windows.net/thumb/%';

UPDATE "PinTranslation"
SET "longFormSummary" = replace("longFormSummary", 'https://chronopin.blob.core.windows.net/thumb/', 'https://img.chronopin.com/thumb/')
WHERE "longFormSummary" LIKE '%https://chronopin.blob.core.windows.net/thumb/%';

UPDATE "RestaurantContent"
SET "profile" = replace("profile"::text, 'https://chronopin.blob.core.windows.net/thumb/', 'https://img.chronopin.com/thumb/')::jsonb
WHERE "profile"::text LIKE '%https://chronopin.blob.core.windows.net/thumb/%';

UPDATE "RestaurantContentTranslation"
SET "profile" = replace("profile"::text, 'https://chronopin.blob.core.windows.net/thumb/', 'https://img.chronopin.com/thumb/')::jsonb
WHERE "profile"::text LIKE '%https://chronopin.blob.core.windows.net/thumb/%';

UPDATE "RestaurantSpecialVenue"
SET "profile" = replace("profile"::text, 'https://chronopin.blob.core.windows.net/thumb/', 'https://img.chronopin.com/thumb/')::jsonb
WHERE "profile"::text LIKE '%https://chronopin.blob.core.windows.net/thumb/%';

UPDATE "RestaurantSpecialVenueTranslation"
SET "profile" = replace("profile"::text, 'https://chronopin.blob.core.windows.net/thumb/', 'https://img.chronopin.com/thumb/')::jsonb
WHERE "profile"::text LIKE '%https://chronopin.blob.core.windows.net/thumb/%';

SELECT "pinBaseCacheRebuild"();

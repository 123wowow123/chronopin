-- Sending messages and uploading media require verified fixture accounts.
UPDATE "User" SET "emailVerifiedDateTime" = now() WHERE id IN (994001, 994002);
-- The reader can report the administrator's photo and post a dish review.
UPDATE "Pin" SET "sourceUrl" = 'https://venue.example.invalid/fixture' WHERE id = 994001;
INSERT INTO "RestaurantContent" ("sourceKey", profile, enabled)
VALUES ('venue.example.invalid/fixture', '{"menu":{"menus":[
    {"label":"Lunch","items":[{"category":"Starters","name":"Soup"},{"category":"Plates","name":"Pasta"}]},
    {"label":"Dinner","items":[{"category":"Plates","name":"Burger"}]}
]}}', true) ON CONFLICT DO NOTHING;
INSERT INTO "PinPhoto" (id, "userId", "pinId", "blobName") OVERRIDING SYSTEM VALUE
VALUES (994001, 994001, 994001, '/assets/logo.svg') ON CONFLICT DO NOTHING;

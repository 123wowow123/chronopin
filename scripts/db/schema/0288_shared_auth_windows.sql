-- The web processes use the same session secret to key an opaque, scoped
-- identifier. Store no raw IP address, email address or authentication data.
CREATE TABLE IF NOT EXISTS "AuthWindow" (
    bucket bytea PRIMARY KEY,
    attempts integer NOT NULL CHECK (attempts > 0),
    expires timestamptz NOT NULL
);
CREATE INDEX IF NOT EXISTS "AuthWindow_expires_idx" ON "AuthWindow"(expires);

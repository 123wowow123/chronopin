-- Private review inbox. Keep the photos out of public pin/media storage.
CREATE TABLE IF NOT EXISTS "RescueVeggiesMatch" (
  receipt uuid PRIMARY KEY,
  pest text NOT NULL,
  feedback text NOT NULL CHECK (feedback IN ('yes', 'no', 'unsure')),
  jpeg bytea NOT NULL CHECK (octet_length(jpeg) BETWEEN 1 AND 800000),
  received timestamptz NOT NULL DEFAULT now()
);
REVOKE ALL ON TABLE "RescueVeggiesMatch" FROM PUBLIC;
CREATE INDEX IF NOT EXISTS "RescueVeggiesMatch_received_idx" ON "RescueVeggiesMatch"(received);

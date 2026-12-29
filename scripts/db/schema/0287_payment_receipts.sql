-- Multiple notifications can refer to a single payment. Consume its identifier
-- in the same transaction as the entitlement to avoid granting it twice.
CREATE TABLE IF NOT EXISTS "PaymentReceipt" (
    "reference" text PRIMARY KEY,
    "utcCreatedDateTime" timestamptz NOT NULL DEFAULT now()
);

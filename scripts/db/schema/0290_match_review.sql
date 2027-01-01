ALTER TABLE "RescueVeggiesMatch"
    ADD COLUMN decision text NOT NULL DEFAULT 'pending' CHECK (decision IN ('pending','approved','rejected')),
    ADD COLUMN identification text,
    ADD COLUMN revision integer NOT NULL DEFAULT 0,
    ADD COLUMN history jsonb NOT NULL DEFAULT '[]',
    ADD CONSTRAINT approved_has_label CHECK (decision <> 'approved' OR identification IS NOT NULL);
CREATE INDEX "RescueVeggiesMatch_queue" ON "RescueVeggiesMatch"(decision, received DESC, receipt);

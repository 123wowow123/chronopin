CREATE TABLE "JinseiScore" (
  "day" date NOT NULL,
  "player" text NOT NULL,
  "userId" integer REFERENCES "User" ("id") ON DELETE CASCADE,
  "score" smallint NOT NULL CHECK ("score" BETWEEN 0 AND 30),
  "achievedAt" timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY ("day", "player")
);
CREATE INDEX "JinseiScore_rank" ON "JinseiScore" ("day", "score" DESC, "achievedAt", "player");

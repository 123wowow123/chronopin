-- Steam concurrent players on a game pin. Valve's Web API gives only the
-- current count, with no history, so - unlike PinSeries (0062), which stores
-- handles and reads the numbers on view - the server samples the count hourly
-- and keeps a daily roll-up. History starts the day an app is attached.
--
-- PinSteamApp     which Steam apps a pin charts. A pin may carry both a demo
--                 and the full game; the full game is not sampled while Steam
--                 still lists it as coming soon.
-- SteamPlayerDay  one row per app per UTC day: the highest reading, and the
--                 sum and count of readings (for the average). Keyed by app,
--                 not pin, so re-attaching or a second pin keeps the history.
--
-- Pin#update() never touches either and neither is in PinBaseView.
CREATE TABLE "PinSteamApp" (
  "pinId"     integer NOT NULL REFERENCES "Pin" ("id") ON DELETE CASCADE,
  "appId"     integer NOT NULL,
  "kind"      varchar(4) NOT NULL,
  "createdAt" timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY ("pinId", "appId"),
  CONSTRAINT "CK_PinSteamApp_appId" CHECK ("appId" > 0),
  CONSTRAINT "CK_PinSteamApp_kind" CHECK ("kind" IN ('game', 'demo'))
);

CREATE TABLE "SteamPlayerDay" (
  "appId"         integer NOT NULL,
  "day"           date NOT NULL,
  "peak"          integer NOT NULL,
  "total"         bigint NOT NULL,
  "samples"       integer NOT NULL,
  "lastSampledAt" timestamptz NOT NULL,
  PRIMARY KEY ("appId", "day"),
  CONSTRAINT "CK_SteamPlayerDay_counts" CHECK ("peak" >= 0 AND "total" >= 0 AND "samples" > 0)
);

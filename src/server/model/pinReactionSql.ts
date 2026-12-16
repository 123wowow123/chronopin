// A pin's reactions (Like.reaction, 0281) as columns on a pin query over
// "Pin": how many of each were given, and the viewer's own.

export const PIN_REACTIONS = `(SELECT jsonb_object_agg("r"."reaction", "r"."n")
   FROM (SELECT "lr"."reaction", COUNT(*)::integer AS "n" FROM "Like" AS "lr"
         WHERE "lr"."pinId" = "Pin"."id" AND "lr"."utcDeletedDateTime" IS NULL
         GROUP BY "lr"."reaction") AS "r") AS "reactions"`;

// userParam is the query's placeholder for the viewer's id, e.g. '$1'.
export const myPinReaction = (userParam: string) => `(SELECT "mr"."reaction" FROM "Like" AS "mr"
   WHERE "mr"."userId" = ${userParam} AND "mr"."pinId" = "Pin"."id" AND "mr"."utcDeletedDateTime" IS NULL) AS "myReaction"`;

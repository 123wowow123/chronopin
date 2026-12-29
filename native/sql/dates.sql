SELECT "id","title","description","sourceUrl","address","tip","utcStartDateTime","utcEndDateTime","allDay","alwaysShow","utcCreatedDateTime","utcUpdatedDateTime"
    FROM "DateTime" AS "d"
    WHERE $1 <= "d"."utcStartDateTime" AND $2 > "d"."utcStartDateTime"
    ORDER BY "d"."utcStartDateTime", "d"."id"

SELECT pe.name,pe."photoUrl",concat_ws(' · ',nullif(pe.office,''),nullif(pe.party,'')) AS line,
 (SELECT count(*)::int FROM "PinPerson" l JOIN "Pin" p ON l."pinId"=p.id AND p."utcDeletedDateTime" IS NULL WHERE l."personId"=pe.id) AS count
 FROM "Person" pe WHERE pe.name ~* $1 AND NOT EXISTS(
 SELECT 1 FROM jsonb_to_recordset($2::jsonb) b(axis text,op text,minimum numeric)
 CROSS JOIN LATERAL(SELECT max((ph.axes->b.axis->>'score')::numeric) score FROM "PersonPhase" ph WHERE ph."personId"=pe.id) s
 WHERE score IS NULL OR NOT CASE op WHEN '<' THEN score<minimum WHEN '<=' THEN score<=minimum
 WHEN '>' THEN score>minimum WHEN '=' THEN score=minimum ELSE score>=minimum END)
 ORDER BY count DESC,pe.name LIMIT 5

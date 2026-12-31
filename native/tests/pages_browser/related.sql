-- A long page whose related cards start below the viewport even on desktop.
INSERT INTO "Company" (id, name) VALUES (980101, 'Layout Checks') ON CONFLICT DO NOTHING;
INSERT INTO "Pin" (id, "userId", title, "utcStartDateTime", "companyId", description)
SELECT n, 994001, 'Spacing sample ' || n, timestamp '2030-03-10' + (n - 980101) * interval '1 day', 980101,
       repeat('<p>Sample ' || n || ' for layout and menu checks.</p>', CASE WHEN n = 980101 THEN 75 ELSE 3 END)
FROM generate_series(980101, 980106) AS n ON CONFLICT DO NOTHING;

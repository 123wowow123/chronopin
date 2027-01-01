WITH col AS (
 SELECT c.table_name AS name, jsonb_agg(jsonb_build_object(
 'name',c.column_name,'type',c.data_type,'udt',c.udt_name,'nullable',c.is_nullable='YES',
 'hasDefault',c.column_default IS NOT NULL OR c.is_identity='YES',
 'generated',c.is_generated='ALWAYS' OR coalesce(c.identity_generation='ALWAYS',false)) ORDER BY c.ordinal_position) AS columns
 FROM information_schema.columns c JOIN information_schema.tables t USING(table_schema,table_name)
 WHERE c.table_schema='public' AND t.table_type='BASE TABLE' AND c.table_name NOT IN ('Session','spatial_ref_sys','PaymentReceipt','AuthWindow','RescueVeggiesMatch')
 AND NOT (c.table_name='User' AND c.column_name IN ('password','salt'))
 AND NOT (c.table_name='PushSubscription' AND c.column_name IN ('auth','p256dh'))
 AND ($1::text IS NULL OR c.table_name=$1)
 GROUP BY c.table_name
), pk AS (
 SELECT tc.table_name AS name,jsonb_agg(k.column_name ORDER BY k.ordinal_position) AS keys
 FROM information_schema.table_constraints tc JOIN information_schema.key_column_usage k
 USING(table_schema,table_name,constraint_name)
 WHERE tc.table_schema='public' AND tc.constraint_type='PRIMARY KEY' GROUP BY tc.table_name
)
SELECT jsonb_build_object('name',name,'columns',columns,'primaryKey',coalesce(keys,'[]'),
 'access',CASE WHEN name IN ('RestaurantContent','RestaurantSpecialVenue','schemaMigrations','PinBaseCache','PinTagCache','PinConfidence','PinSearchQuality','PinAddressPlace','AdminAudit') THEN 'read' ELSE 'write' END,
 'notes','[]'::jsonb)
 FROM col LEFT JOIN pk USING(name) ORDER BY name

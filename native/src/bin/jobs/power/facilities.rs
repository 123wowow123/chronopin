use super::*;
const SAVE_DC:&str=r#"INSERT INTO "PinDatacenter"
 ("pinId","waterGallonsPerDay","waterBasis",chips,"chipModel","h100Equivalents",acres,sqft,buildings,generators,cooling,"powerSource","sourceUrl",note)
 SELECT $1,r."waterGallonsPerDay",r."waterBasis",r.chips,r."chipModel",r."h100Equivalents",r.acres,r.sqft,r.buildings,r.generators,r.cooling,r."powerSource",r."sourceUrl",r.note
 FROM jsonb_populate_record(NULL::"PinDatacenter",$2) r
 ON CONFLICT ("pinId") DO UPDATE SET
 "waterGallonsPerDay"=coalesce("PinDatacenter"."waterGallonsPerDay",excluded."waterGallonsPerDay"),
 "waterBasis"=CASE WHEN "PinDatacenter"."waterGallonsPerDay" IS NULL THEN excluded."waterBasis" ELSE "PinDatacenter"."waterBasis" END,
 chips=coalesce("PinDatacenter".chips,excluded.chips),"chipModel"=coalesce("PinDatacenter"."chipModel",excluded."chipModel"),
 "h100Equivalents"=coalesce("PinDatacenter"."h100Equivalents",excluded."h100Equivalents"),
 acres=coalesce("PinDatacenter".acres,excluded.acres),sqft=coalesce("PinDatacenter".sqft,excluded.sqft),
 buildings=coalesce("PinDatacenter".buildings,excluded.buildings),generators=coalesce("PinDatacenter".generators,excluded.generators),
 cooling=coalesce("PinDatacenter".cooling,excluded.cooling),"powerSource"=coalesce("PinDatacenter"."powerSource",excluded."powerSource"),
 "sourceUrl"=coalesce("PinDatacenter"."sourceUrl",excluded."sourceUrl"),note=coalesce("PinDatacenter".note,excluded.note),"checkedAt"=now()"#;
const SAVE_MW:&str=r#"INSERT INTO "PinPower" ("pinId",megawatts,kind,source,"sourceUrl",note) VALUES($1,$2::float8,'usage','hand',$3,'IT capacity from cited facility data') ON CONFLICT DO NOTHING"#;
const SAVE_ENERGY:&str=r#"INSERT INTO "PinEnergy" ("pinId",gwh,basis,"sourceUrl",note,"checkedAt") VALUES($1,$2::float8,'calculated',$3,'Calculated from MW capacity at 60% load factor',now()) ON CONFLICT DO NOTHING"#;
pub(super) fn estimated(mw:f64)->i64{(mw*1000.*24.*0.7*0.6*0.45*0.264172).round()as i64}
pub(super) fn enrich(dc:&mut V,mw:Option<f64>){
 if dc["waterGallonsPerDay"].is_null()&&let Some(mw)=mw&&estimated(mw)>0{dc["waterGallonsPerDay"]=estimated(mw).into();dc["waterBasis"]="estimated".into()}
}
pub(super) async fn save(tx:&Transaction<'_>,id:i32,v:&V)->Result<()>{
 let url=v["sourceUrl"].as_str();
 if let Some(mw)=positive(&v["megawatts"]){
 tx.execute(SAVE_MW,&[&id,&mw,&url]).await?;
 let gwh=(mw*8.76*0.6*10.).round()/10.;
 if gwh>0.{tx.execute(SAVE_ENERGY,&[&id,&gwh,&url]).await?;}
 }
 tx.execute(SAVE_DC,&[&id,v]).await?;Ok(())
}
fn escape(s:&str)->String{s.replace('&',"&amp;").replace('<',"&lt;").replace('>',"&gt;").replace('"',"&quot;")}
pub(super) async fn create(tx:&Transaction<'_>,record:&V,author:Option<i32>,apply:bool)->Result<Option<i32>>{
 let url=txt(record,"sourceUrl");
 if !url::Url::parse(url).is_ok_and(|u|u.scheme()=="https"&&u.has_host()&&u.username().is_empty()&&u.password().is_none()){return Err(format!("Invalid citation {url}").into())}
 if apply{tx.query_one("SELECT pg_advisory_xact_lock(hashtextextended($1,0))",&[&url]).await?;}
 if tx.query_opt(r#"SELECT 1 FROM "Pin" WHERE "sourceUrl"=$1 LIMIT 1"#,&[&url]).await?.is_some(){return Ok(None)}
 if !apply{return Ok(Some(0))}
 let author:i32=tx.query_opt(r#"SELECT id FROM "User" WHERE "utcDeletedDateTime" IS NULL AND (id=$1::int OR ($1 IS NULL AND "userName"='@TechDesk')) ORDER BY id LIMIT 1"#,&[&author]).await?.ok_or("Provide --author ID for a local active author")?.get(0);
 let owner=txt(record,"owner");
 let company:Option<i32>=if owner.is_empty(){None}else{Some(tx.query_one(r#"INSERT INTO "Company"(name) VALUES($1) ON CONFLICT(name) DO UPDATE SET name="Company".name RETURNING id"#,&[&owner]).await?.get(0))};
 let date=txt(record,"date").parse::<NaiveDate>()?;
 let title=txt(record,"title");let description=format!("<p>{}</p>",escape(txt(record,"description")));
 let summary=format!("<p>{}<cite data-ref=\"{}\"></cite></p>",escape(txt(record,"description")),escape(url));
 let pos=shapes::point(record);
 let id:i32=tx.query_one(r#"INSERT INTO "Pin"(title,description,"longFormSummary","sourceUrl",address,location,"companyId",price,"priceCurrency","dateConfidence","dateConfidenceReasoning","utcStartDateTime","allDay","userId")
 VALUES($1,$2,$3,$4,$5,CASE WHEN $6::float8 IS NOT NULL THEN ST_SetSRID(ST_MakePoint($6,$7::float8),4326)::geography END,$8,$9::float8,CASE WHEN $9 IS NOT NULL THEN 'USD' END,'estimated','Dated to the cited campus dataset milestone',$10::date::timestamp AT TIME ZONE 'UTC',true,$11) RETURNING id"#,&[&title,&description,&summary,&url,&record["address"].as_str(),&pos.map(|p|p[0]),&pos.map(|p|p[1]),&company,&positive(&record["price"]),&date,&author]).await?.get(0);
 tx.execute(r#"INSERT INTO "PinTag"("pinId",name,kind,source) SELECT $1,name,CASE WHEN name IN ('Infrastructure','Energy') THEN 'category' ELSE 'topic' END,'user' FROM unnest(ARRAY['Data Centers','Infrastructure','Energy']) tags(name) ON CONFLICT DO NOTHING"#,&[&id]).await?;
 tx.execute(r#"INSERT INTO "PinReference"("pinId",url,title,confidence,reasoning) VALUES($1,$2,$3,90,'Published facility dataset')"#,&[&id,&url,&title]).await?;
 save(tx,id,&record["data"]).await?;
 Ok(Some(id))
}
static MGD:LazyLock<Regex>=LazyLock::new(||Regex::new(r"(?i)(\d+(?:\.\d+)?)\s*(?:MGD|million\s+gallons?\s+(?:of\s+water\s+)?(?:per|a)\s+day)").unwrap());
static GPD:LazyLock<Regex>=LazyLock::new(||Regex::new(r"(?i)(\d{1,3}(?:,\d{3})+|\d{4,9})\s*(?:gallons?\s+(?:of\s+water\s+)?(?:per|a)\s+day|gal/d|gpd)").unwrap());
static ACRES:LazyLock<Regex>=LazyLock::new(||Regex::new(r"(?i)(\d{1,3}(?:,\d{3})*(?:\.\d+)?)\s*(?:-|\s)?acres?\b").unwrap());
static MSQFT:LazyLock<Regex>=LazyLock::new(||Regex::new(r"(?i)(\d+(?:\.\d+)?)\s*million\s*(?:sq\.?\s*ft\.?|square\s*feet|square-foot)").unwrap());
static SQFT:LazyLock<Regex>=LazyLock::new(||Regex::new(r"(?i)(\d{1,3}(?:,\d{3})+)\s*(?:sq\.?\s*ft\.?|square\s*feet|square-foot)").unwrap());
static BLDG:LazyLock<Regex>=LazyLock::new(||Regex::new(r"(?i)\b(\d{1,3})\s+(?:data\s+center\s+|hyperscale\s+|compute\s+)?buildings?\b").unwrap());
static GEN:LazyLock<Regex>=LazyLock::new(||Regex::new(r"(?i)\b(\d{1,4})\s+(?:backup\s+|emergency\s+|diesel\s+|tier\s+4\s+|natural\s+gas\s+){0,3}generators?\b").unwrap());
static CHIP:LazyLock<Regex>=LazyLock::new(||Regex::new(r"(?i)(\d{1,3}(?:,\d{3})+|\d+\s*k)\s*(NVIDIA\s+(?:GB200|GB300|B200|H100|H200|Blackwell|Rubin)|AMD\s+MI3\d\dX?|AWS\s+Trainium\d?|Trainium\d?|Google\s+TPU\s*v\d\w*|TPU\s*v\d\w*|H100|H200|GB200|B200)\s*(?:GPUs?|chips?|accelerators?|superchips?)?").unwrap());

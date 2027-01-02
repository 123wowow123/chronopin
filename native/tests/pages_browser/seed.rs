//! The same page records drive the HTTP and real-browser suites.
use base64::{Engine, engine::general_purpose::STANDARD};

pub async fn pages(db: &tokio_postgres::Client, password: &str) -> String {
    let salt = b"test-html-pages!";
    let mut digest = [0; 64];
    pbkdf2::pbkdf2_hmac::<sha2::Sha512>(password.as_bytes(), salt, 210000, &mut digest);
    let hash = format!("pbkdf2$210000${}", STANDARD.encode(digest));
    db.execute(r#"INSERT INTO "User"(id,"userName","firstName","lastName",email,password,salt,role,birthday,about)
        VALUES(994001,'@pageadmin','Test','Admin','adminpages@example.invalid',$1,$2,'admin','1990-03-21','</textarea><script>alert(9)</script>'),
        (994002,'@pagereader','Test','Reader','readerpages@example.invalid',$1,$2,'user',NULL,NULL)
        ON CONFLICT(id) DO NOTHING"#,&[&hash,&STANDARD.encode(salt)]).await.unwrap();
    db.batch_execute(r#"INSERT INTO "Company"(id,name) VALUES(994001,'Page Works') ON CONFLICT DO NOTHING;
        INSERT INTO "Pin"(id,"userId",title,"utcStartDateTime","companyId") VALUES (994001,994001,'First page',now(),994001) ON CONFLICT DO NOTHING;
        INSERT INTO "Pin"(id,"userId",title,"utcStartDateTime","sourceUrl",description) VALUES (994029,994001,'Indexed page',now()-interval '1 year','https://example.invalid/one',repeat('Sitemap fixture. ',80)) ON CONFLICT DO NOTHING;
        INSERT INTO "PinReference"(id,"pinId",url,confidence) VALUES (994029,994029,'https://example.invalid/two',80),(994030,994029,'https://example.invalid/three',80) ON CONFLICT DO NOTHING;
        INSERT INTO "CompanyProduct"(id,"companyId",name) VALUES(994001,994001,'Example') ON CONFLICT DO NOTHING;
        INSERT INTO "CompanyProductPin"("productId","pinId") VALUES (994001,994001) ON CONFLICT DO NOTHING;
        INSERT INTO "Person"(id,slug,name) VALUES(994001,'page-person','Page Person') ON CONFLICT DO NOTHING;
        -- The guest menu shows only filings from the last day.
        INSERT INTO "PersonTrade"(id,"personId",chamber,"filingId",asset,ticker,"txType","txDate","filedDate","sourceUrl")
        OVERRIDING SYSTEM VALUE VALUES(994001,994001,'house','test-pages','Page Works','TEST','purchase',current_date,current_date,'https://example.invalid/filing')
        ON CONFLICT(id) DO UPDATE SET "filedDate"=current_date,"txDate"=current_date;
        INSERT INTO "PinTag"(id,"pinId",name,kind,source) VALUES(994001,994001,'Page Guide','topic','user'),(994002,994001,'Food','category','user') ON CONFLICT DO NOTHING;
        INSERT INTO "Listing"(id,"pinId","userId",kind,title,description,photos,status,"utcDeletedDateTime") VALUES
        (994501,994001,994002,'item','Camera & lens','Camera kit',ARRAY['listing/fixture.jpg'],'available',NULL),
        (994502,994001,994002,'item','Sold fixture','',ARRAY['listing/fixture.jpg'],'sold',NULL),
        (994503,994001,994002,'item','Removed fixture','',ARRAY['listing/fixture.jpg'],'available',now())
        ON CONFLICT DO NOTHING;
        INSERT INTO "IndustryForecast"(id,industry,slug,title,tags) VALUES(994001,'Pages','pages','Sample report',ARRAY['Page Guide']) ON CONFLICT DO NOTHING;"#).await.unwrap();
    hash
}

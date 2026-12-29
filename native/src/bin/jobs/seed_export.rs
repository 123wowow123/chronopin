// Export uses one database snapshot and streams each JSON array through a
// cursor. Never mix files from different runs or overwrite an existing seed.
use super::*;
use std::os::unix::fs::DirBuilderExt;

const SELECTION: &str = r#"
CREATE TEMP TABLE kept_user ON COMMIT DROP AS SELECT id FROM "User"
 WHERE email IS NULL OR email !~* '^e2e-[a-z0-9-]+@example\.com$';
CREATE UNIQUE INDEX ON kept_user(id);
CREATE TEMP TABLE kept_pin ON COMMIT DROP AS SELECT id FROM "Pin" WHERE "userId" IN (SELECT id FROM kept_user);
CREATE UNIQUE INDEX ON kept_pin(id);
CREATE TEMP TABLE kept_company ON COMMIT DROP AS SELECT id FROM "Company" c
 WHERE NOT EXISTS(SELECT FROM "Pin" p WHERE p."companyId"=c.id AND p.id NOT IN (SELECT id FROM kept_pin))
 OR EXISTS(SELECT FROM "Pin" p WHERE p."companyId"=c.id AND p.id IN (SELECT id FROM kept_pin));
CREATE UNIQUE INDEX ON kept_company(id);
CREATE TEMP VIEW kept_comment AS SELECT id FROM "Comment" WHERE "userId" IN (SELECT id FROM kept_user) AND "pinId" IN (SELECT id FROM kept_pin);
CREATE TEMP VIEW kept_listing AS SELECT id FROM "Listing" WHERE "userId" IN (SELECT id FROM kept_user) AND "pinId" IN (SELECT id FROM kept_pin);
CREATE TEMP VIEW kept_conversation AS SELECT id FROM "Conversation" WHERE "userLowId" IN (SELECT id FROM kept_user) AND "userHighId" IN (SELECT id FROM kept_user);
CREATE TEMP VIEW kept_source AS SELECT DISTINCT "sourceId" AS id FROM "PinSource" WHERE "pinId" IN (SELECT id FROM kept_pin);
"#;

const PINS: &str = r#"
SELECT (to_jsonb(p)-'location'-'marketVolume'-'marketVolumeAt') || jsonb_build_object(
 'user',jsonb_build_object('id',u.id,'userName',u."userName"),'company',c.name,'companyWikiUrl',c."wikiUrl",
 'latitude',ST_Y(p.location::geometry),'longitude',ST_X(p.location::geometry),
 'categories',ARRAY(SELECT name FROM "PinTag" WHERE "pinId"=p.id AND kind='category' ORDER BY id),
 'media',ARRAY(SELECT to_jsonb(m)||jsonb_build_object('weight',pm.weight) FROM "PinMedium" pm JOIN "Medium" m ON pm."mediumId"=m.id WHERE pm."pinId"=p.id AND pm."utcDeletedDateTime" IS NULL ORDER BY pm.id),
 'merchants',ARRAY(SELECT to_jsonb(m) FROM "Merchant" m WHERE "pinId"=p.id ORDER BY id),
 'ratings',ARRAY(SELECT to_jsonb(r) FROM "PinRating" r WHERE "pinId"=p.id ORDER BY id),
 'references',ARRAY(SELECT to_jsonb(r)||jsonb_build_object('addedByUserId',k.id) FROM "PinReference" r LEFT JOIN kept_user k ON k.id=r."addedByUserId" WHERE r."pinId"=p.id ORDER BY r.id),
 'favorites',ARRAY(SELECT to_jsonb(f) FROM "Favorite" f WHERE "pinId"=p.id AND "userId" IN(SELECT id FROM kept_user) ORDER BY id),
 'likes',ARRAY(SELECT to_jsonb(l) FROM "Like" l WHERE "pinId"=p.id AND "userId" IN(SELECT id FROM kept_user) ORDER BY id)
) FROM "Pin" p JOIN "User" u ON u.id=p."userId" LEFT JOIN "Company" c ON c.id=p."companyId" WHERE p.id IN(SELECT id FROM kept_pin) ORDER BY p.id"#;

// Every query here emits exactly one JSON value per row.
fn query(table: &str) -> String {
    let filter=match table{
        "Pin"=>return PINS.into(),
        "User"=> "id IN (SELECT id FROM kept_user)",
        "UserPublic"=>return r#"SELECT to_jsonb(t) FROM (SELECT id,"userName","firstName","lastName","pictureUrl",role,"utcCreatedDateTime" FROM "User" WHERE id IN (SELECT id FROM kept_user) ORDER BY id) t"#.into(),
        "Company"=>return r#"SELECT to_jsonb(c)||jsonb_build_object('parentCompanyId',k.id) FROM "Company" c LEFT JOIN kept_company k ON c."parentCompanyId"=k.id WHERE c.id IN (SELECT id FROM kept_company) ORDER BY c.id"#.into(),
        "Comment"=> "id IN (SELECT id FROM kept_comment)",
        "CommentReaction"=>r#""commentId" IN(SELECT id FROM kept_comment) AND "userId" IN(SELECT id FROM kept_user)"#,
        "Follow"=>r#""followerId" IN(SELECT id FROM kept_user) AND "followeeId" IN(SELECT id FROM kept_user)"#,
        "UserBlock"=>r#""blockerId" IN(SELECT id FROM kept_user) AND "blockedId" IN(SELECT id FROM kept_user)"#,
        "ThreadWatch"|"PinNotInterested"=>r#""userId" IN(SELECT id FROM kept_user) AND "pinId" IN(SELECT id FROM kept_pin)"#,
        "CompanyBlock"|"CompanyFollow"=>r#""userId" IN(SELECT id FROM kept_user) AND "companyId" IN(SELECT id FROM kept_company)"#,
        "PinDuplicate"=>return r#"SELECT to_jsonb(d)||jsonb_build_object('decidedByUserId',u.id) FROM "PinDuplicate" d LEFT JOIN kept_user u ON u.id=d."decidedByUserId" WHERE "pinId" IN(SELECT id FROM kept_pin) AND "otherPinId" IN(SELECT id FROM kept_pin) ORDER BY "pinId","otherPinId""#.into(),
        "PinUpdate"=>return r#"SELECT to_jsonb(t)||jsonb_build_object('userId',u.id,'relatedPinId',p.id) FROM "PinUpdate" t LEFT JOIN kept_user u ON t."userId"=u.id LEFT JOIN kept_pin p ON t."relatedPinId"=p.id WHERE "pinId" IN(SELECT id FROM kept_pin) ORDER BY t.id"#.into(),
        "AiFeedback"=>r#""pinId" IN(SELECT id FROM kept_pin) AND ("userId" IS NULL OR "userId" IN(SELECT id FROM kept_user))"#,
        "CompanyExecutive"|"ProductPicture"|"CompanyRelation"=>r#""companyId" IN(SELECT id FROM kept_company)"#,
        "PinTickerPrice"=>r#""pinTickerId" IN(SELECT id FROM "PinTicker" WHERE "pinId" IN (SELECT id FROM kept_pin))"#,
        "Listing"=>"id IN(SELECT id FROM kept_listing)",
        "ListingRating"=>r#""listingId" IN(SELECT id FROM kept_listing) AND "raterId" IN(SELECT id FROM kept_user) AND "rateeId" IN(SELECT id FROM kept_user)"#,
        "Conversation"=>"id IN(SELECT id FROM kept_conversation)",
        "ConversationMember"=>r#""conversationId" IN(SELECT id FROM kept_conversation)"#,
        "Message"=>return r#"SELECT to_jsonb(m)||jsonb_build_object('listingId',k.id) FROM "Message" m LEFT JOIN kept_listing k ON k.id=m."listingId" WHERE "conversationId" IN(SELECT id FROM kept_conversation) ORDER BY m.id"#.into(),
        "MessageReport"=>r#""messageId" IN(SELECT id FROM "Message" WHERE "conversationId" IN(SELECT id FROM kept_conversation)) AND "userId" IN(SELECT id FROM kept_user)"#,
        "Source"=>return r#"SELECT to_jsonb(s)-'text' FROM "Source" s WHERE id IN(SELECT id FROM kept_source) ORDER BY id"#.into(),
        "SourceText"=>return r#"SELECT jsonb_build_object('id',id,'text',text) FROM "Source" WHERE id IN(SELECT id FROM kept_source) AND text IS NOT NULL ORDER BY id"#.into(),
        "SourceWiki"=>r#""sourceId" IN(SELECT id FROM kept_source)"#,
        "OkfLintFinding"=>r#"("pinId" IS NULL OR "pinId" IN(SELECT id FROM kept_pin)) AND ("sourceId" IS NULL OR "sourceId" IN(SELECT id FROM kept_source))"#,
        "OkfLintScan"=>r#"CASE WHEN "check"='contradiction' THEN "subjectId" IN(SELECT id FROM kept_pin) ELSE "subjectId" IN(SELECT id FROM kept_source) END"#,
        name if name.starts_with("Person")=>"true",
        _=>r#""pinId" IN (SELECT id FROM kept_pin)"#,
    };
    format!(r#"SELECT to_jsonb(t) FROM "{table}" t WHERE {filter} ORDER BY t.ctid"#)
}

async fn array(tx: &Transaction<'_>, out: &mut impl Write, table: &str) -> Result<()> {
    let sql = format!(
        "DECLARE seed_rows NO SCROLL CURSOR FOR SELECT data::text FROM ({}) AS rows(data)",
        query(table)
    );
    tx.batch_execute(&sql)
        .await
        .map_err(|e| format!("{table}: {e:?}"))?;
    out.write_all(b"[")?;
    let mut count = 0;
    loop {
        let batch = tx.query("FETCH FORWARD 250 FROM seed_rows", &[]).await?;
        for row in &batch {
            if count != 0 {
                out.write_all(b",\n")?;
            }
            out.write_all(row.get::<_, &str>(0).as_bytes())?;
            count += 1;
        }
        if batch.len() < 250 {
            break;
        }
    }
    tx.batch_execute("CLOSE seed_rows").await?;
    out.write_all(b"]")?;
    println!("Exported {count} {table} rows");
    Ok(())
}

pub(super) async fn save(tx: &Transaction<'_>, dir: &Path, scope: &str) -> Result<()> {
    if !matches!(
        scope,
        "all" | "public" | "translations" | "private" | "sources" | "stocks" | "people"
    ) {
        return Err("Unsupported --only scope".into());
    }
    fs::DirBuilder::new().mode(0o700).create(dir)?;
    fs::write(dir.join(".incomplete"), "Backup did not finish\n")?;
    tx.batch_execute(SELECTION).await?;
    let file =
        |key: &str| fs::File::create_new(dir.join(format!("seed{key}.json"))).map(BufWriter::new);
    if matches!(scope, "all" | "public") {
        for &(name, table) in [
            ("UsersPublic", "UserPublic"),
            ("Companies", "Company"),
            ("Pins", "Pin"),
        ]
        .iter()
        .chain(FLAT)
        {
            let mut out = file(name)?;
            array(tx, &mut out, table).await?;
            out.flush()?;
        }
    }
    if scope == "all" {
        let mut out = file("Users")?;
        array(tx, &mut out, "User").await?;
        out.flush()?;
    }
    for &(group, key, tables) in GROUPS {
        if scope != "all" && scope != group {
            continue;
        }
        let mut out = file(key)?;
        out.write_all(b"{")?;
        for (i, &(key, table)) in tables.iter().enumerate() {
            if i != 0 {
                out.write_all(b",\n")?;
            }
            write!(out, "\"{key}\":")?;
            array(tx, &mut out, table).await?;
        }
        out.write_all(b"}")?;
        out.flush()?;
    }
    if matches!(scope, "all" | "sources") {
        let mut out = GzEncoder::new(
            BufWriter::new(fs::File::create_new(dir.join("seedSourceTexts.json.gz"))?),
            Compression::default(),
        );
        array(tx, &mut out, "SourceText").await?;
        out.finish()?.flush()?;
    }
    if matches!(scope, "all" | "translations") {
        translations(tx, dir, true).await?;
    }
    Ok(())
}

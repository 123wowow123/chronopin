use super::copy::*;
use super::*;
pub(super) async fn sponsor(
    db: &mut Client,
    input: &Value,
    run: Option<i32>,
    write: bool,
) -> Result<Value> {
    // Production publishing has its own explicit switch and credential. A
    // missing credential or failed request must never silently change targets.
    let api = if env::var("CHRONOPIN_PUBLISH_AD_TRANSLATIONS").as_deref() == Ok("1") {
        Some(crate::remote_admin::Admin::new(
            &env::var("JOBS_PROD_BASE")?,
            Some(env::var("CHRONOPIN_PUBLISH_TOKEN")?),
        )?)
    } else if let Ok(origin) = env::var("CHRONOPIN_JOBS_ORIGIN") {
        Some(crate::remote_admin::Admin::new(&origin, None)?)
    } else {
        None
    };
    if !write {
        let after = input["after"]
            .as_i64()
            .unwrap_or(0)
            .clamp(0, i32::MAX as i64) as i32;
        let limit = input["limit"].as_i64().unwrap_or(25).clamp(1, 25);
        if let Some(api) = api {
            return api
                .call(
                    "GET",
                    &format!("/api/admin/sponsored-ads/translations?after={after}&limit={limit}"),
                    None,
                )
                .await;
        }
        let rows=db.query(r#"SELECT jsonb_build_object('id',id,'title',title,'body',body,'translations',translations) FROM "SponsoredAd" WHERE "autoTranslate" AND id>$1 ORDER BY id LIMIT $2"#,&[&after,&limit]).await?;
        let mut next = Value::Null;
        let mut ads = vec![];
        for (i, row) in rows.iter().enumerate() {
            let mut v = copy::export(row.get(0));
            if i + 1 == limit as usize {
                next = v["id"].clone()
            }
            if v["missingLocales"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
            {
                v.as_object_mut()
                    .unwrap()
                    .retain(|k, _| !matches!(k.as_str(), "translations" | "locales"));
                ads.push(v);
            }
        }
        return Ok(json!({"ads":ads,"nextAfter":next}));
    }
    let id = input["adId"]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| *n > 0)
        .ok_or("Invalid ad id")?;
    if let Some(api) = api {
        let payload =
            json!({"sourceHash":input["sourceHash"],"translations":input["translations"]});
        let result = api
            .call(
                "POST",
                &format!("/api/admin/sponsored-ads/{id}/translations"),
                Some(&payload),
            )
            .await?;
        let tx = db.transaction().await?;
        action(
            &tx,
            run,
            "save_ad_translations",
            None,
            "",
            &format!("Ad {id}: saved {} translations", result["saved"]),
        )
        .await?;
        tx.commit().await?;
        return Ok(result);
    }
    let tx = db.transaction().await?;
    let src:Value=tx.query_one(r#"SELECT jsonb_build_object('title',title,'body',body) FROM "SponsoredAd" WHERE id=$1 FOR UPDATE"#,&[&id]).await?.get(0);
    if copy::hash(&src) != input["sourceHash"] {
        return Err("Ad changed, refresh before translating".into());
    }
    let entries = input["translations"]
        .as_object()
        .filter(|o| !o.is_empty())
        .ok_or("Missing translations")?;
    let mut saved = json!({});
    for (lang, v) in entries {
        if !LANGUAGES.contains(&lang.as_str()) {
            return Err("Unsupported language".into());
        }
        saved[lang] = translation(v, &src).ok_or("Invalid ad copy")?;
    }
    let enabled:bool=tx.query_one(r#"UPDATE "SponsoredAd" SET translations=translations||$2::jsonb,"utcUpdatedDateTime"=now() WHERE id=$1 RETURNING "autoTranslate""#,&[&id,&saved]).await?.get(0);
    let locales = entries.keys().cloned().collect::<Vec<_>>();
    action(
        &tx,
        run,
        "save_ad_translations",
        None,
        "",
        &format!("Ad {id}: saved translations ({})", locales.join(", ")),
    )
    .await?;
    tx.commit().await?;
    Ok(
        json!({"saved":locales.len(),"locales":locales,"sourceHash":input["sourceHash"],"autoTranslate":enabled}),
    )
}

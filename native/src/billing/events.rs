use super::*;
use chrono::{DateTime, Utc};
use deadpool_postgres::Transaction;
use hmac::{Hmac, Mac};
fn valid(raw: &[u8], header: &str, secret: &str, now: i64) -> bool {
    if secret.is_empty() {
        return false;
    }
    let fields = header
        .split(',')
        .filter_map(|s| s.trim().split_once('='))
        .collect::<Vec<_>>();
    let Some((_, timestamp)) = fields.iter().find(|(k, _)| *k == "t") else {
        return false;
    };
    if !timestamp.bytes().all(|c| c.is_ascii_digit())
        || timestamp
            .parse::<i64>()
            .map_or(true, |t| now.abs_diff(t) > 300)
    {
        return false;
    }
    let Ok(mut mac) = Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()) else {
        return false;
    };
    mac.update(timestamp.as_bytes());
    mac.update(b".");
    mac.update(raw);
    fields.iter().any(|&(k, v)| {
        if k != "v1" || v.len() != 64 || !v.is_ascii() {
            return false;
        }
        let mut bytes = [0; 32];
        for (i, b) in bytes.iter_mut().enumerate() {
            let Ok(x) = u8::from_str_radix(&v[i * 2..i * 2 + 2], 16) else {
                return false;
            };
            *b = x
        }
        mac.clone().verify_slice(&bytes).is_ok()
    })
}
fn user(v: &V) -> Option<i32> {
    v.as_str()?.parse().ok().filter(|n| *n > 0)
}
fn ident(v: &V) -> Result<&str> {
    v.as_str()
        .or_else(|| v["id"].as_str())
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 255
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
        .ok_or(BAD)
}
fn end(v: &V) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp(
        v["current_period_end"]
            .as_i64()
            .or_else(|| v["items"]["data"][0]["current_period_end"].as_i64())?,
        0,
    )
}
async fn receipt(tx: &Transaction<'_>, id: &str) -> Result<bool> {
    Ok(tx
        .execute(
            r#"INSERT INTO "PaymentReceipt" (reference) VALUES($1) ON CONFLICT DO NOTHING"#,
            &[&id],
        )
        .await
        .map_err(db_error)?
        == 1)
}
async fn paid(tx: &Transaction<'_>, o: &V) -> Result<()> {
    let m = &o["metadata"];
    let session = ident(&o["id"])?;
    if !receipt(tx, session).await? {
        return Ok(());
    }
    let customer = o["customer"].as_str();
    if let Some(id) = user(&m["sponsoredAdId"]) {
        let sub = o["subscription"].as_str();
        tx.execute(r#"UPDATE "SponsoredAd" AS a SET status=CASE WHEN u.role='admin' THEN 'active' ELSE 'in_review' END,"approvedDateTime"=CASE WHEN u.role='admin' THEN now() END,"utcUpdatedDateTime"=now(),"paidDateTime"=now(),"stripePaymentIntent"=$2,"stripeSessionId"=$3,"stripeSubscriptionId"=$4,"stripeCustomerId"=$5 FROM "User" u WHERE a.id=$1 AND a."userId"=u.id AND a.status='draft' AND a."stripeSessionId"=$3 AND a."needsRefund" IS NOT TRUE"#,&[&id,&o["payment_intent"].as_str(),&session,&sub,&customer]).await.map_err(db_error)?;
        return Ok(());
    }
    let heavy = user(&m["heavyUserId"]);
    let Some(id) = heavy.or_else(|| user(&m["prepaidUserId"])) else {
        return Ok(());
    };
    tx.query_one("SELECT pg_advisory_xact_lock(4489,$1)", &[&id])
        .await
        .map_err(db_error)?;
    let plan = if heavy.is_some() {
        tx.execute(
            include_str!("month.sql"),
            &[&id, &customer, &session, &30i32],
        )
        .await
        .map_err(db_error)?;
        if m["heavyMethod"] != "wechat" {
            return Ok(());
        }
        "heavy"
    } else {
        m["prepaidPlan"]
            .as_str()
            .filter(|p| matches!(*p, "premium" | "adfree" | "bundle"))
            .ok_or(BAD)?
    };
    tx.execute(include_str!("prepaid.sql"), &[&id, &plan, &session, &30i32])
        .await
        .map_err(db_error)?;
    Ok(())
}
async fn subscribe(tx: &Transaction<'_>, s: &V, fallback: Option<i32>) -> Result<()> {
    let m = &s["metadata"];
    let sub = ident(&s["id"])?;
    let customer = ident(&s["customer"])?;
    let status = s["status"].as_str().ok_or(BAD)?;
    let end = end(s);
    let cancel = s["cancel_at_period_end"].as_bool().unwrap_or(false);
    if user(&m["sponsoredAdId"]).is_some() {
        let ended = matches!(status, "canceled" | "incomplete_expired" | "unpaid");
        tx.execute(r#"UPDATE "SponsoredAd" SET "cancelAtPeriodEnd"=($2 OR $4),"currentPeriodEnd"=coalesce($3,"currentPeriodEnd"),status=CASE WHEN $4 AND status IN ('active','paused') THEN 'completed' ELSE status END,"utcUpdatedDateTime"=now() WHERE "stripeSubscriptionId"=$1"#,&[&sub,&cancel,&end,&ended]).await.map_err(db_error)?;
        return Ok(());
    }
    if let Some(id) = user(&m["heavyUserId"]) {
        tx.execute(
            include_str!("subscription.sql"),
            &[&id, &customer, &sub, &status, &end, &cancel],
        )
        .await
        .map_err(db_error)?;
        return Ok(());
    }
    let bundle = user(&m["bundleUserId"]);
    let premium = user(&m["premiumUserId"]);
    let id = match bundle
        .or(premium)
        .or_else(|| user(&m["userId"]))
        .or(fallback)
    {
        Some(n) => n,
        None => {
            let Some(row) = tx
                .query_opt(
                    r#"SELECT "userId" FROM "AdFreeSubscription" WHERE "stripeCustomerId"=$1"#,
                    &[&customer],
                )
                .await
                .map_err(db_error)?
            else {
                return Ok(());
            };
            row.get(0)
        }
    };
    for table in ["AdFreeSubscription", "PremiumSubscription"] {
        if bundle.is_none() && ((table == "PremiumSubscription") != premium.is_some()) {
            continue;
        }
        let sql = format!(
            r#"INSERT INTO "{table}"("userId","stripeCustomerId","stripeSubscriptionId",status,"currentPeriodEnd","cancelAtPeriodEnd") VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT ("userId") DO UPDATE SET "stripeCustomerId"=$2,"stripeSubscriptionId"=$3,status=$4,"currentPeriodEnd"=$5,"cancelAtPeriodEnd"=$6,"utcUpdatedDateTime"=now()"#
        );
        tx.execute(&sql, &[&id, &customer, &sub, &status, &end, &cancel])
            .await
            .map_err(db_error)?;
    }
    Ok(())
}
pub(super) async fn receive(State(app): State<App>, h: HeaderMap, body: Bytes) -> Result<Json<V>> {
    let header = h
        .get("stripe-signature")
        .and_then(|s| s.to_str().ok())
        .ok_or(BAD)?;
    if !valid(
        &body,
        header,
        &env("STRIPE_WEBHOOK_SECRET")?,
        Utc::now().timestamp(),
    ) {
        return Err(BAD);
    }
    let event: V = serde_json::from_slice(&body).map_err(|_| BAD)?;
    let o = &event["data"]["object"];
    let kind = event["type"].as_str().ok_or(BAD)?;
    let completed = matches!(
        kind,
        "checkout.session.completed" | "checkout.session.async_payment_succeeded"
    );
    let ad = user(&o["metadata"]["sponsoredAdId"]).is_some();
    let refresh = if kind.starts_with("customer.subscription.") {
        Some(ident(&o["id"])?)
    } else if completed && o["mode"] == "subscription" && !ad {
        Some(ident(&o["subscription"])?)
    } else {
        None
    };
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if let Some(sub) = refresh {
        tx.query_one("SELECT pg_advisory_xact_lock(4491,hashtext($1))", &[&sub])
            .await
            .map_err(db_error)?;
        let current = stripe(&format!("subscriptions/{sub}"), None).await?;
        if ident(&current["id"])? != sub {
            return Err(BAD);
        }
        subscribe(&tx, &current, user(&o["client_reference_id"])).await?;
    } else if completed
        && o["payment_status"] == "paid"
        && (o["mode"] == "payment" || ad && o["mode"] == "subscription")
    {
        paid(&tx, o).await?;
    } else if kind == "invoice.paid" && o["billing_reason"] == "subscription_cycle" {
        if let Some(sub) = o["subscription"]
            .as_str()
            .or_else(|| o["parent"]["subscription_details"]["subscription"].as_str())
        {
            if receipt(&tx, ident(&o["id"])?).await? {
                let end = o["lines"]["data"][0]["period"]["end"]
                    .as_i64()
                    .and_then(|t| DateTime::<Utc>::from_timestamp(t, 0));
                tx.execute(r#"UPDATE "SponsoredAd" SET "impressionsServed"=0,"currentPeriodEnd"=coalesce($2,"currentPeriodEnd"),status=CASE WHEN status='completed' THEN 'active' ELSE status END,"utcUpdatedDateTime"=now() WHERE "stripeSubscriptionId"=$1 AND plan='monthly' AND status IN ('active','paused','completed')"#,&[&sub,&end]).await.map_err(db_error)?;
            }
        }
    }
    tx.commit().await.map_err(db_error)?;
    Ok(Json(json!({"received":true})))
}
#[test]
fn signature_covers_unchanged_body() {
    let mut signer = Hmac::<sha2::Sha256>::new_from_slice(b"test").unwrap();
    signer.update(b"1000.{}");
    let h = format!("t=1000,v1=bad,v1={:x}", signer.finalize().into_bytes());
    assert!(valid(b"{}", &h, "test", 1001));
    assert!(!valid(b"{ }", &h, "test", 1001));
    assert!(!valid(b"{}", &h, "test", 1301));
}

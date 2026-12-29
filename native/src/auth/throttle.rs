//! Fixed windows shared between replicas, including during a rolling restart.
//! Use the database clock and a single atomic upsert per bucket. Redis is an
//! optional, evictable read cache, so it is not authoritative for auth.
use super::*;
use chrono::{DateTime, Utc};

const CLAIM: &str = r#"
INSERT INTO "AuthWindow" AS w (bucket, attempts, expires)
VALUES ($1, 1, statement_timestamp() + $2::int * interval '1 second')
ON CONFLICT (bucket) DO UPDATE SET
 attempts = CASE WHEN w.expires <= statement_timestamp() THEN 1 ELSE w.attempts+1 END,
 expires = CASE WHEN w.expires <= statement_timestamp() THEN excluded.expires ELSE w.expires END
WHERE w.expires <= statement_timestamp() OR w.attempts < $3
RETURNING expires"#;
const PRUNE: &str = r#"DELETE FROM "AuthWindow" WHERE bucket IN (
 SELECT bucket FROM "AuthWindow" WHERE expires <= statement_timestamp()
 ORDER BY expires LIMIT 128 FOR UPDATE SKIP LOCKED
)"#;

#[derive(Debug)]
pub(super) struct Claim {
    key: Vec<u8>,
    expires: DateTime<Utc>,
}
impl Claim {
    // Only release an unused single-attempt reservation, never a newer window.
    pub(super) async fn release(self, app: &App) -> Result<()> {
        let db = app.pool.get().await.map_err(db_error)?;
        db.execute(
            r#"DELETE FROM "AuthWindow" WHERE bucket=$1 AND expires=$2 AND attempts=1"#,
            &[&self.key, &self.expires],
        )
        .await
        .map_err(db_error)?;
        Ok(())
    }
}

fn bucket(secret: &str, scope: &str, value: &str) -> Vec<u8> {
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC key");
    mac.update(b"chronopin.auth.window\0");
    mac.update(scope.as_bytes());
    mac.update(b"\0");
    mac.update(value.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

pub(super) async fn claim(
    app: &App,
    scope: &str,
    value: &str,
    max: i32,
    seconds: i32,
) -> Result<Claim> {
    let key = bucket(app.secret.as_deref().ok_or(OFF)?, scope, value);
    let db = app.pool.get().await.map_err(db_error)?;
    // Bounded, indexed cleanup amortized across traffic, independent of any
    // single worker. Expiry is enforced even if no cleanup task has run.
    if rand::random::<u8>() % 32 == 0 {
        db.execute(PRUNE, &[]).await.map_err(db_error)?;
    }
    let stmt = db.prepare_cached(CLAIM).await.map_err(db_error)?;
    let row = db
        .query_opt(&stmt, &[&key, &seconds, &max])
        .await
        .map_err(db_error)?
        .ok_or(StatusCode::TOO_MANY_REQUESTS)?;
    Ok(Claim {
        key,
        expires: row.get(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scoped_identifiers() {
        let key = bucket("secret", "email", "user@example.invalid");
        assert_eq!(key.len(), 32);
        assert_ne!(key, bucket("secret", "signup", "user@example.invalid"));
        assert_ne!(key, bucket("other", "email", "user@example.invalid"));
    }
    #[tokio::test]
    #[ignore = "requires private PostGIS network"]
    async fn shared_auth_cycle() {
        let url = std::env::var("DATABASE_URL").unwrap();
        assert_eq!(
            url::Url::parse(&url).unwrap().host_str(),
            Some("cp-rust-test-db")
        );
        let replica = || App {
            pool: crate::Pool::builder(crate::Manager::new(
                url.parse().unwrap(),
                tokio_postgres::NoTls,
            ))
            .max_size(4)
            .build()
            .unwrap()
            .into(),
            origin: "https://example.invalid".into(),
            redis: None,
            secret: Some("fixture-only".into()),
        };
        let apps = [replica(), replica()];
        let id = rand::random::<u64>().to_string();
        let results =
            futures_util::future::join_all((0..40).map(|i| claim(&apps[i % 2], "ip", &id, 15, 60)))
                .await;
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 15);
        assert_eq!(
            results
                .iter()
                .filter(|r| matches!(r, Err(StatusCode::TOO_MANY_REQUESTS)))
                .count(),
            25
        );
        // Exercise the real password handler on alternating replicas. Switching
        // IPs and changing case must not reset the email window.
        for i in 0..16 {
            let email = format!("{id}@example.invalid");
            let email = if i % 2 == 0 {
                email
            } else {
                format!(" {} ", email.to_uppercase())
            };
            let peer = format!("192.0.2.{}:443", i + 1).parse().unwrap();
            let status = login(
                State(apps[i % 2].clone()),
                ConnectInfo(peer),
                HeaderMap::new(),
                Json(json!({"email":email,"password":""})),
            )
            .await
            .map(|res| res.status())
            .unwrap_or_else(|s| s);
            assert_eq!(
                status,
                if i < 15 {
                    StatusCode::UNAUTHORIZED
                } else {
                    StatusCode::TOO_MANY_REQUESTS
                }
            );
        }
        let one = claim(&apps[0], "verify", &id, 1, 60).await.unwrap();
        assert_eq!(
            claim(&replica(), "verify", &id, 1, 60).await.unwrap_err(),
            StatusCode::TOO_MANY_REQUESTS
        );
        let db = apps[1].pool.get().await.unwrap();
        db.execute(
            r#"UPDATE "AuthWindow" SET expires=now()-interval '1 second' WHERE bucket=$1"#,
            &[&one.key],
        )
        .await
        .unwrap();
        let fresh = claim(&apps[1], "verify", &id, 1, 60).await.unwrap();
        one.release(&apps[0]).await.unwrap();
        assert_eq!(
            claim(&apps[0], "verify", &id, 1, 60).await.unwrap_err(),
            StatusCode::TOO_MANY_REQUESTS
        );
        fresh.release(&apps[0]).await.unwrap();
        claim(&apps[1], "verify", &id, 1, 60).await.unwrap();
        db.execute(PRUNE, &[]).await.unwrap();
    }
}

use super::*;
use axum::body::Bytes;
use sha2::{Digest, Sha256};
const TICKS: usize = 1848;
// Replay the fixed 60Hz input stream. Never trust a client-provided score.
fn replay(controls: &str) -> Result<i16> {
    if controls.len() != TICKS {
        return Err(BAD);
    }
    let mut y: f64 = 0.5;
    let mut speed = 0.;
    let drag = 1. - (-0.1_f64).exp();
    let mut lights: [(f64, f64, bool); 30] = std::array::from_fn(|i| {
        (
            2.6 + i as f64 * 0.93,
            0.5 + 0.25 * (i as f64 * 0.73).sin(),
            false,
        )
    });
    for (i, b) in controls.bytes().enumerate() {
        let target = match b {
            b'1' => -0.43,
            b'0' => 0.32,
            _ => return Err(BAD),
        };
        speed += (target - speed) * drag;
        y = (y + speed / 60.).clamp(0.12, 0.9);
        let time = (i + 1) as f64 / 60.;
        for (at, height, hit) in &mut lights {
            if !*hit && (*at - time).abs() < 0.09 && (*height - y).abs() < 0.065 {
                *hit = true
            }
        }
    }
    Ok(lights.iter().filter(|l| l.2).count() as i16)
}
pub(super) async fn score(State(app): State<App>, h: HeaderMap, bytes: Bytes) -> Result<Response> {
    if bytes.len() > 4096 {
        return Err(S::PAYLOAD_TOO_LARGE);
    }
    if !auth::same_origin(&app, &h) {
        return Err(S::FORBIDDEN);
    }
    let body = alerts::read(&h, &bytes)?;
    let score = replay(body["controls"].as_str().ok_or(BAD)?)?;
    let uid = auth::viewer(&app, &h).await?;
    let user = (uid > 0).then_some(uid);
    let db = app.pool.get().await.map_err(db_error)?;
    let mut cookie = None;
    let player = if uid > 0 {
        format!("user:{uid}")
    } else {
        let token = match crate::cookie(&h, "jinsei-guest").filter(|s| !s.is_empty()) {
            Some(token) => token,
            None => {
                let token: String = db
                    .query_one("SELECT gen_random_uuid()::text", &[])
                    .await
                    .map_err(db_error)?
                    .try_get(0)
                    .map_err(db_error)?;
                let secure = if app.origin.starts_with("https://") {
                    "; Secure"
                } else {
                    ""
                };
                cookie=Some(header::HeaderValue::from_str(&format!("jinsei-guest={token}; HttpOnly; SameSite=Lax; Path=/api/jinsei; Max-Age=172800{secure}")).map_err(db_error)?);
                token
            }
        };
        format!("guest:{}", hex::encode(Sha256::digest(token.as_bytes())))
    };
    db.execute(r#"INSERT INTO "JinseiScore"(day,player,"userId",score) VALUES ((now() AT TIME ZONE 'UTC')::date,$1,$2,$3)
 ON CONFLICT (day,player) DO UPDATE SET score=excluded.score,"achievedAt"=now() WHERE excluded.score>"JinseiScore".score"#,&[&player,&user,&score]).await.map_err(db_error)?;
    drop(db);
    let mut response = board(State(app)).await?;
    if let Some(value) = cookie {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    Ok(response)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_checks_all_ticks() {
        assert_eq!(replay(&"00101".repeat(370)[..TICKS]).unwrap(), 3);
        assert_eq!(replay(&"0".repeat(TICKS)).unwrap(), 0);
        assert!(replay(&"1".repeat(TICKS - 1)).is_err());
        assert!(replay(&"x".repeat(TICKS)).is_err());
    }
}

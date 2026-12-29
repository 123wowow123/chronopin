//! Workstation-only session refresh. Never accept secrets from argv or a terminal.
#[cfg(not(unix))]
fn main() {
    eprintln!("admin_login requires Unix file permissions.");
    std::process::exit(1)
}

#[cfg(unix)]
#[tokio::main(flavor = "current_thread")]
async fn main() {
    if let Err(message) = workstation::run().await {
        eprintln!("admin_login: {message}");
        std::process::exit(1)
    }
}

#[cfg(unix)]
mod workstation {
    use reqwest::header::{HeaderMap, SET_COOKIE};
    use std::{
        env, fs,
        io::{self, IsTerminal, Read, Write},
        os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        path::{Path, PathBuf},
        time::Duration,
    };
    type Result<T> = std::result::Result<T, &'static str>;
    const PROD: &str = "https://www.chronopin.com";
    const USAGE: &str = "usage: admin_login --base ORIGIN --email ADDRESS [--allow-production] [--out FILE] < password-stream";
    const PRIVATE: &str =
        "use --out FILE in a private directory (0700) on storage supporting Unix permissions";
    struct Config {
        base: String,
        email: String,
        out: PathBuf,
        custom: bool,
    }
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Config> {
        let (mut base, mut email, mut file, mut prod) = (None, None, None, false);
        while let Some(flag) = args.next() {
            match flag.as_str() {
                "--allow-production" if !prod => prod = true,
                "--base" if base.is_none() => base = Some(args.next().ok_or(USAGE)?),
                "--email" if email.is_none() => email = Some(args.next().ok_or(USAGE)?),
                "--out" if file.is_none() => file = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
                _ => return Err(USAGE),
            }
        }
        let email = email
            .filter(|s| {
                s.contains('@')
                    && s.len() <= 254
                    && !s.chars().any(|c| c.is_whitespace() || c.is_control())
            })
            .ok_or(USAGE)?;
        let raw = base.ok_or(USAGE)?;
        let url = url::Url::parse(&raw).map_err(|_| USAGE)?;
        let base = url.origin().ascii_serialization();
        if raw.strip_suffix('/').unwrap_or(&raw) != base
            || !matches!(url.scheme(), "http" | "https")
            || url.port() == Some(0)
        {
            return Err("expected an exact, canonical HTTP(S) origin without credentials or path");
        }
        let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if !(local && !prod || prod && base == PROD) {
            return Err(
                "use a loopback origin, or explicitly select https://www.chronopin.com with --allow-production",
            );
        }
        let custom = file.is_some();
        let out = file.unwrap_or_else(|| {
            PathBuf::from(if prod {
                ".scrape/admin.token"
            } else {
                ".scrape/admin-local.token"
            })
        });
        if out.file_name().is_none()
            || out.ends_with(if prod {
                "admin-local.token"
            } else {
                "admin.token"
            })
        {
            return Err("invalid output file for this origin");
        }
        Ok(Config {
            base,
            email,
            out,
            custom,
        })
    }
    fn password(reader: impl Read) -> Result<String> {
        let mut raw = String::new();
        reader
            .take(8193)
            .read_to_string(&mut raw)
            .map_err(|_| "invalid password input")?;
        if raw.ends_with('\n') {
            raw.pop();
            if raw.ends_with('\r') {
                raw.pop();
            }
        }
        if raw.is_empty() || raw.len() > 8192 || raw.contains(['\r', '\n', '\0']) {
            return Err("expected one nonempty password on stdin");
        }
        Ok(raw)
    }
    fn session(headers: &HeaderMap) -> Result<String> {
        let cookies = headers.get_all(SET_COOKIE);
        let mut tokens = cookies
            .iter()
            .filter_map(|h| h.to_str().ok()?.split(';').next()?.strip_prefix("token="));
        let token = tokens.next().ok_or("missing login cookie")?;
        if tokens.next().is_some()
            || token.is_empty()
            || token.len() > 8192
            || !token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return Err("invalid login cookie");
        }
        Ok(token.to_owned())
    }
    fn admin_response(body: &[u8]) -> bool {
        serde_json::from_slice::<serde_json::Value>(body)
            .ok()
            .is_some_and(|v| {
                v["tables"].as_array().is_some_and(|rows| {
                    !rows.is_empty() && rows.iter().all(|r| r["name"].is_string())
                })
            })
    }
    async fn verified(c: &Config, pw: String) -> Result<String> {
        let http = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .resolve("localhost", std::net::SocketAddr::from(([127, 0, 0, 1], 0)))
            .timeout(Duration::from_secs(25))
            .build()
            .map_err(|_| "HTTP setup failed")?;
        let response = http
            .post(format!("{}/auth/local", c.base))
            .json(&serde_json::json!({"email":c.email,"password":pw}))
            .send()
            .await
            .map_err(|_| "sign-in request failed")?;
        if response.status() != reqwest::StatusCode::OK {
            return Err("sign-in failed");
        }
        let token = session(response.headers())?;
        drop(response);
        let mut check = http
            .get(format!("{}/api/admin/db", c.base))
            .bearer_auth(&token)
            .send()
            .await
            .map_err(|_| "admin check failed")?;
        if check.status() != reqwest::StatusCode::OK {
            return Err("admin access denied");
        }
        let mut body = Vec::new();
        while let Some(chunk) = check.chunk().await.map_err(|_| "admin check failed")? {
            if body.len() + chunk.len() > 8 * 1024 * 1024 {
                return Err("unexpected admin response");
            }
            body.extend_from_slice(&chunk);
        }
        if !admin_response(&body) {
            return Err("invalid admin response");
        }
        Ok(token)
    }
    fn validate_target(file: &Path, uid: u32) -> Result<()> {
        match fs::symlink_metadata(file) {
            Ok(m)
                if m.is_file() && m.nlink() == 1 && m.uid() == uid && m.mode() & 0o777 == 0o600 =>
            {
                Ok(())
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            _ => Err("refusing a linked, shared, or non-private output file"),
        }
    }
    fn store(c: &Config, token: &str) -> Result<()> {
        let dir = c
            .out
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        if !c.custom && !dir.try_exists().map_err(|_| PRIVATE)? {
            fs::DirBuilder::new()
                .mode(0o700)
                .create(dir)
                .map_err(|_| PRIVATE)?;
        }
        let parent = fs::symlink_metadata(dir).map_err(|_| PRIVATE)?;
        if !parent.is_dir() || parent.mode() & (if c.custom { 0o077 } else { 0o022 }) != 0 {
            return Err(PRIVATE);
        }
        let tmp = dir.join(format!(".admin-refresh-{:032x}", rand::random::<u128>()));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(|_| PRIVATE)?;
        let result = (|| {
            let meta = file.metadata().map_err(|_| PRIVATE)?;
            if meta.mode() & 0o777 != 0o600 || meta.uid() != parent.uid() {
                return Err(PRIVATE);
            }
            validate_target(&c.out, meta.uid())?;
            file.write_all(token.as_bytes())
                .and_then(|_| file.sync_all())
                .map_err(|_| "private write failed")?;
            validate_target(&c.out, meta.uid())?;
            fs::rename(&tmp, &c.out).map_err(|_| "could not replace login file")
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }
    pub(super) async fn run() -> Result<()> {
        let c = parse(env::args().skip(1))?;
        if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
            return Err("offline mode is enabled");
        }
        if io::stdin().is_terminal() {
            return Err("provide password via a private pipe, never an interactive terminal");
        }
        let token = verified(&c, password(io::stdin().lock())?).await?;
        store(&c, &token)?;
        println!(
            "{} admin check HTTP 200, private session saved",
            if c.base == PROD {
                "production"
            } else {
                "local"
            }
        );
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        fn options(base: &str, extra: &[&str]) -> Result<Config> {
            parse(
                ["--base", base, "--email", "fixture@example.org"]
                    .into_iter()
                    .chain(extra.iter().copied())
                    .map(String::from),
            )
        }
        #[test]
        fn explicit_origin_and_input() {
            assert!(options(PROD, &[]).is_err());
            assert!(options(PROD, &["--allow-production"]).is_ok());
            assert!(options("http://localhost:3000", &[]).is_ok());
            assert!(options("http://127.0.0.1", &["--password", "fixture"]).is_err());
            for origin in [
                "https://www.chronopin.com.evil.invalid",
                "http://www.chronopin.com",
                "http://x@localhost",
                "http://localhost/other",
                "http://localhost?x",
            ] {
                assert!(options(origin, &["--allow-production"]).is_err());
                assert!(options(origin, &[]).is_err());
            }
            assert_eq!(password(&b" preserve  \r\n"[..]).unwrap(), " preserve  ");
            assert!(password(&b"one\ntwo"[..]).is_err());
        }
        #[test]
        fn validates_cookie_and_catalog() {
            let mut h = HeaderMap::new();
            h.append(SET_COOKIE, "other=value; HttpOnly".parse().unwrap());
            assert!(session(&h).is_err());
            h.append(SET_COOKIE, "token=a.b.c; Path=/; HttpOnly".parse().unwrap());
            assert_eq!(session(&h).unwrap(), "a.b.c");
            h.append(SET_COOKIE, "token=duplicate".parse().unwrap());
            assert!(session(&h).is_err());
            assert!(admin_response(br#"{"tables":[{"name":"Fixture"}]}"#));
            assert!(!admin_response(b"<html>sign in</html>"));
            assert!(!admin_response(br#"{"tables":[]}"#));
        }
        #[test]
        fn private_atomic_refresh() {
            let root = env::temp_dir().join(format!("admin-test-{:032x}", rand::random::<u128>()));
            fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
            let mut c = options("http://localhost:3000", &[]).unwrap();
            c.custom = true;
            c.out = root.join("fixture");
            if fs::metadata(&root).unwrap().mode() & 0o077 != 0 {
                // Some removable volumes silently ignore the requested mode.
                assert!(store(&c, "initial").is_err());
                assert!(!c.out.exists());
                fs::remove_dir(root).unwrap();
                return;
            }
            store(&c, "initial").unwrap();
            store(&c, "replacement").unwrap();
            assert_eq!(fs::metadata(&c.out).unwrap().mode() & 0o777, 0o600);
            let target = c.out.clone();
            c.out = root.join("link");
            std::os::unix::fs::symlink(&target, &c.out).unwrap();
            assert!(store(&c, "rejected").is_err());
            assert_eq!(fs::read_to_string(target).unwrap(), "replacement");
            fs::remove_dir_all(root).unwrap();
        }
    }
}

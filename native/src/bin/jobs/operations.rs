use super::*;
use std::{
    io::Write,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use tokio_postgres::{Config, config::Host};

fn paths() -> Vec<String> {
    let mut list = vec!["/api/pins/tag-counts".into()];
    list.extend(["1d", "1w", "1m"].map(|s| format!("/api/pins/tag-counts?created_within={s}")));
    list.extend(
        [
            "anime",
            "movie",
            "game",
            "restaurant",
            "music",
            "sports",
            "tv",
        ]
        .map(|s| format!("/api/pins/tag-counts?q={s}")),
    );
    list.extend(
        [
            "/",
            "/search",
            "/sitemap.xml",
            "/sitemap-restaurants.xml",
            "/robots.txt",
        ]
        .map(String::from),
    );
    list
}
async fn hit(http: &reqwest::Client, url: url::Url, seconds: u64) -> Result<u16> {
    let mut response = http
        .get(url)
        .timeout(Duration::from_secs(seconds))
        .send()
        .await?;
    let status = response.status().as_u16();
    while response.chunk().await?.is_some() {}
    Ok(status)
}
async fn warm(args: &[String]) -> Result<()> {
    let flags = parse(args, &["dry-run"], &["base"])?;
    let base = remote_admin::origin(flags.get("base").ok_or("Provide --base URL")?)?;
    if flags.contains_key("dry-run") {
        for p in paths() {
            println!("{}", base.join(&p)?)
        }
        return Ok(());
    }
    if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err("Network disabled".into());
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    warm_cache(client, base, Duration::from_millis(500)).await
}

async fn warm_cache(client: reqwest::Client, base: url::Url, pause: Duration) -> Result<()> {
    for i in 1..=24 {
        if matches!(hit(&client, base.clone(), 10).await, Ok(200..=399)) {
            break;
        }
        if i == 24 {
            return Err("Warm-up skipped, server unavailable".into());
        }
        tokio::time::sleep(pause * 10).await;
    }
    let mut failed = 0;
    for p in paths() {
        let url = base.join(&p)?;
        let mut status = 0;
        for i in 0..4 {
            if i > 0 {
                tokio::time::sleep(pause * (i * 10)).await
            }
            let started = Instant::now();
            status = hit(&client, url.clone(), 120).await.unwrap_or(0);
            println!("{status:03} {:.3}s {p}", started.elapsed().as_secs_f64());
            if status == 200 {
                break;
            }
        }
        if status != 200 {
            failed += 1
        }
        tokio::time::sleep(pause).await;
    }
    if failed > 0 {
        return Err(format!("{failed} paths did not return 200").into());
    }
    Ok(())
}

struct Local {
    host: String,
    port: u16,
    user: String,
    password: Option<String>,
    target: String,
}
impl Local {
    fn new(url: &str, target: &str) -> Result<Self> {
        let c = url.parse::<Config>().map_err(|_| "Invalid DATABASE_URL")?;
        if target.is_empty()
            || target.len() > 63
            || target.starts_with('-')
            || !target
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || matches!(
                target.to_ascii_lowercase().as_str(),
                "postgres" | "template0" | "template1"
            )
            || c.get_dbname() != Some(target)
        {
            return Err("Use a non-system --target database matching DATABASE_URL".into());
        }
        let host = match c.get_hosts() {
            [Host::Tcp(s)] if matches!(s.as_str(), "localhost" | "127.0.0.1") => "127.0.0.1",
            [Host::Tcp(s)] if s == "::1" => "::1",
            _ => return Err("Only a single local loopback PostgreSQL server is supported".into()),
        };
        if !c.get_hostaddrs().is_empty() || c.get_ports().len() > 1 {
            return Err("Host overrides are forbidden".into());
        }
        Ok(Self {
            host: host.into(),
            port: c.get_ports().first().copied().unwrap_or(5432),
            user: c
                .get_user()
                .filter(|s| !s.is_empty())
                .ok_or("Specify a database user")?
                .into(),
            password: c
                .get_password()
                .map(|v| String::from_utf8(v.to_vec()))
                .transpose()?,
            target: target.into(),
        })
    }
    async fn connect(&self, name: &str) -> Result<Client> {
        let mut c = Config::new();
        c.host(&self.host)
            .port(self.port)
            .dbname(name)
            .user(&self.user)
            .connect_timeout(Duration::from_secs(10));
        if let Some(p) = &self.password {
            c.password(p);
        }
        let (client, connection) = c.connect(NoTls).await?;
        tokio::spawn(async move {
            if let Err(e) = connection.await {
                eprintln!("Local database connection: {e}")
            }
        });
        Ok(client)
    }
    fn command(&self, name: &str) -> Command {
        let mut cmd = Command::new(name);
        for (key, _) in env::vars_os() {
            if key.to_string_lossy().starts_with("PG") {
                cmd.env_remove(key);
            }
        }
        cmd.env("PGHOST", &self.host)
            .env("PGPORT", self.port.to_string())
            .env("PGUSER", &self.user)
            .env("PGCONNECT_TIMEOUT", "10")
            .arg("--no-password");
        if let Some(p) = &self.password {
            cmd.env("PGPASSWORD", p);
        }
        cmd
    }
    fn list(&self, file: &Path) -> Result<String> {
        let out = self
            .command("pg_restore")
            .arg("--list")
            .arg(file)
            .stderr(Stdio::inherit())
            .output()?;
        if !out.status.success() {
            return Err("Invalid pg_dump archive".into());
        }
        Ok(String::from_utf8(out.stdout)?)
    }
    fn export(&self, root: &Path, file: &Path) -> Result<()> {
        let path = file
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
            .canonicalize()?;
        if path.starts_with(root.canonicalize()?) {
            return Err("Keep private dumps outside the checkout".into());
        }
        let mut opts = fs::OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let output = opts.open(file)?;
        let result = (|| -> Result<()> {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if output.metadata()?.permissions().mode() & 0o077 != 0 {
                    return Err("Dump destination must support owner-only permissions".into());
                }
            }
            let success = self
                .command("pg_dump")
                .args(["--format=custom", "--no-owner", "--dbname", &self.target])
                .stdout(output)
                .status()?
                .success();
            if !success {
                return Err("pg_dump failed".into());
            }
            self.list(&file.canonicalize()?)?;
            Ok(())
        })();
        if result.is_err() {
            fs::remove_file(file)?
        }
        result
    }
    async fn stage(&self, root: &Path, name: &str, file: &Path, list: &str) -> Result<()> {
        let mut incoming = self.connect(name).await?;
        incoming
            .batch_execute(&fs::read_to_string(root.join(
                "scripts/db/schema/0114_qualify_translation_shape_functions.sql",
            ))?)
            .await?;
        let mut child = self
            .command("pg_restore")
            .args([
                "--dbname",
                name,
                "--no-owner",
                "--no-privileges",
                "--exit-on-error",
                "--use-list=/dev/stdin",
            ])
            .arg(file)
            .stdin(Stdio::piped())
            .spawn()?;
        let sent = child
            .stdin
            .take()
            .ok_or("Missing archive list pipe")?
            .write_all(filter(list).as_bytes());
        if !child.wait()?.success() {
            return Err("pg_restore failed before swap".into());
        }
        sent?;
        migration::run(&mut incoming, root, false).await?;
        let counts=incoming.query_one(r#"SELECT (SELECT count(*) FROM "Pin" WHERE "utcDeletedDateTime" IS NULL), (SELECT count(*) FROM "User" WHERE "utcDeletedDateTime" IS NULL)"#,&[]).await?;
        println!(
            "{} pins, {} users",
            counts.get::<_, i64>(0),
            counts.get::<_, i64>(1)
        );
        Ok(())
    }
    async fn restore(&self, root: &Path, file: &Path, yes: bool) -> Result<()> {
        let file = file.canonicalize()?;
        if !file.is_file() {
            return Err("Expected a regular archive file".into());
        }
        let list = self.list(&file)?;
        let target = &self.target;
        if !yes {
            println!(
                "Validated archive list. Pass --yes to replace local {target} without a backup."
            );
            return Ok(());
        }
        let mut admin = self.connect("postgres").await?;
        admin
            .query_one(
                "SELECT pg_advisory_lock(hashtext('chronopin restore'))",
                &[],
            )
            .await?;
        let pid: i32 = admin
            .query_one("SELECT pg_backend_pid()", &[])
            .await?
            .get(0);
        let name = format!("cp_in_{pid}");
        let previous = format!("cp_old_{pid}");
        if target == &name || target == &previous {
            return Err("Reserved scratch name".into());
        }
        admin
            .batch_execute(&format!("CREATE DATABASE {name} TEMPLATE template0"))
            .await?;
        let result: Result<bool> = async {
            self.stage(root, &name, &file, &list).await?;
            let tx = admin.transaction().await?;
            let exists = tx
                .query_opt("SELECT 1 FROM pg_database WHERE datname=$1", &[target])
                .await?
                .is_some();
            // A busy target fails the transaction. No sessions on the target are terminated.
            if exists {
                tx.batch_execute(&format!("ALTER DATABASE \"{target}\" RENAME TO {previous}"))
                    .await?
            }
            tx.batch_execute(&format!("ALTER DATABASE {name} RENAME TO \"{target}\""))
                .await?;
            tx.commit().await?;
            Ok(exists)
        }
        .await;
        match result {
            Ok(true) => {
                admin
                    .batch_execute(&format!("DROP DATABASE {previous}"))
                    .await
                    .map_err(|e| {
                        format!("Restored {target}, could not remove old database {previous}: {e}")
                    })?;
            }
            Ok(false) => {}
            Err(e) => {
                if let Err(cleanup) = admin
                    .batch_execute(&format!("DROP DATABASE {name} WITH (FORCE)"))
                    .await
                {
                    eprintln!("Failed to remove scratch database {name}: {cleanup}")
                }
                return Err(e);
            }
        }
        println!("Restored local database {target}. Archive retained.");
        Ok(())
    }
}
fn filter(s: &str) -> String {
    s.lines()
        .filter(|l| {
            !["textShape", "translationShapes"]
                .iter()
                .any(|name| l.contains(&format!(" FUNCTION public {name}(")))
        })
        .map(|l| format!("{l}\n"))
        .collect()
}
pub(super) async fn run(root: &Path, cmd: &str, args: &[String]) -> Result<()> {
    if cmd == "warm" {
        return warm(args).await;
    }
    development()?;
    let export = cmd == "db:dump-local";
    let f = parse(
        args,
        if export { &[] } else { &["yes"] },
        &["file", "target"],
    )?;
    let local = Local::new(
        &env::var("DATABASE_URL")?,
        f.get("target").ok_or("Missing --target")?,
    )?;
    let file = Path::new(f.get("file").ok_or("Missing --file")?);
    if export {
        local.export(root, file)
    } else {
        local.restore(root, file, f.contains_key("yes")).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_local_target() {
        let good = "postgres://user@localhost:5433/demo";
        let db = Local::new(good, "demo").unwrap();
        assert_eq!(db.host, "127.0.0.1");
        assert_eq!(db.port, 5433);
        for (url, name) in [
            (good, "wrong"),
            ("postgres://user@remote/demo", "demo"),
            ("postgres://user@127.0.0.1/postgres", "postgres"),
            ("postgres://user@localhost/demo?hostaddr=192.0.2.1", "demo"),
            ("postgres://user@localhost/bad%22", "bad\""),
        ] {
            assert!(Local::new(url, name).is_err())
        }
    }
    #[test]
    fn shape_compat() {
        assert_eq!(
            filter(
                "11; 1 FUNCTION public translationShapes(text) owner\n12; 1 FUNCTION public skip(text) owner\n"
            ),
            "12; 1 FUNCTION public skip(text) owner\n"
        );
    }
    #[test]
    fn warm_routes() {
        let p = paths();
        assert_eq!(p.len(), 16);
        assert_eq!(p.last().unwrap(), "/robots.txt");
        assert!(p.contains(&"/api/pins/tag-counts?q=game".into()));
    }

    #[tokio::test]
    async fn cache_retry_and_order() -> Result<()> {
        use axum::{
            Router,
            http::{StatusCode, Uri},
        };
        use std::sync::{Arc, Mutex};
        let visited = Arc::new(Mutex::new(Vec::new()));
        let requests = visited.clone();
        let router = Router::new().fallback(move |uri: Uri| async move {
            let mut log = requests.lock().unwrap();
            log.push(uri.to_string());
            if log.len() <= 2 || log.len() == 4 {
                StatusCode::SERVICE_UNAVAILABLE
            } else {
                StatusCode::OK
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let base = remote_admin::origin(&format!("http://{}", listener.local_addr()?))?;
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client = reqwest::Client::builder().no_proxy().build()?;
        warm_cache(client, base, Duration::ZERO).await?;
        server.abort();
        let mut expected = vec![String::from("/"); 3];
        expected.push(paths()[0].clone());
        expected.extend(paths());
        assert_eq!(*visited.lock().unwrap(), expected);
        Ok(())
    }
}

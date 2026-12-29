// Run from a trusted operator checkout, never inside the web container.
// The dry run is pure. Only --apply can connect to a Docker context.
use std::{
    env,
    path::Path,
    process::{Command, ExitCode},
    thread,
    time::Duration,
};
#[path = "../release.rs"]
mod release;

type Result<T> = std::result::Result<T, String>;
const USAGE: &str = "rollout deploy|deploy:image|deploy:vm|deploy:faiss --context NAME --image REPOSITORY:COMMIT [--pin ID --proxy https://PUBLIC_HOST] [--file FILE] [--apply]";
#[derive(Debug)]
struct Target {
    context: String,
    image: String,
    file: String,
    pin: Option<u32>,
    proxy: Option<url::Url>,
    build: bool,
    search: bool,
    apply: bool,
}
fn parse(args: &[String]) -> Result<Target> {
    let mut args = args.iter();
    let kind = args.next().ok_or(USAGE)?;
    let build = kind == "deploy:vm";
    let search = kind == "deploy:faiss";
    if !build && !search && !matches!(kind.as_str(), "deploy" | "deploy:image") {
        return Err(USAGE.into());
    }
    let mut opts = std::collections::BTreeMap::new();
    let mut apply = false;
    while let Some(key) = args.next() {
        if key == "--apply" && !apply {
            apply = true;
            continue;
        }
        if !matches!(
            key.as_str(),
            "--context" | "--image" | "--file" | "--pin" | "--proxy"
        ) {
            return Err(USAGE.into());
        }
        let value = args
            .next()
            .filter(|v| !v.is_empty() && !v.starts_with('-') && !v.chars().any(char::is_control))
            .ok_or(USAGE)?;
        if opts.insert(key.as_str(), value.to_owned()).is_some() {
            return Err("Duplicate flag".into());
        }
    }
    let context = opts.remove("--context").ok_or(USAGE)?;
    if !context
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
    {
        return Err("Invalid Docker context".into());
    }
    let image = opts.remove("--image").ok_or(USAGE)?;
    let (name, hash) = image.rsplit_once(':').ok_or("Tag with a full commit")?;
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-./:".contains(&b))
        || hash.len() != 40
        || !hash.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("Expected repository:40-character-commit".into());
    }
    let file = opts
        .remove("--file")
        .unwrap_or_else(|| "native/rollout.yaml".into());
    let pin = opts
        .remove("--pin")
        .map(|s| s.parse::<u32>().map_err(|_| "Invalid pin"))
        .transpose()?;
    if !search && !pin.is_some_and(|n| (1..=i32::MAX as u32).contains(&n)) {
        return Err("Provide a live sample --pin ID".into());
    }
    let proxy = opts.remove("--proxy").map(|s| origin(&s)).transpose()?;
    if search && proxy.is_some() {
        return Err("--proxy is only used for web rollouts".into());
    }
    if !search && apply && proxy.is_none() {
        return Err("An applied web rollout requires --proxy https://PUBLIC_HOST".into());
    }
    Ok(Target {
        context,
        image,
        file,
        pin,
        proxy,
        build,
        search,
        apply,
    })
}
fn require(approved: bool, vm: bool, offline: bool, target: &Target) -> Result<()> {
    if !target.apply {
        return Ok(());
    }
    if offline || !approved {
        return Err("Explicit authorization and DEPLOY_CONFIRMED=1 required. Offline deployment is disabled.".into());
    }
    if !target.search && target.proxy.is_none() {
        return Err("Missing public proxy origin".into());
    }
    if target.build && !vm {
        return Err("A VM build also requires explicit authorization and DEPLOY_ON_VM=1".into());
    }
    Ok(())
}
fn git(args: &[&str]) -> Result<String> {
    let out = Command::new("git")
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("Could not verify source revision".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
fn empty_index(data: &str) -> Result<bool> {
    let v: serde_json::Value =
        serde_json::from_str(data).map_err(|_| "Invalid search health response")?;
    fn counts(v: &serde_json::Value, result: &mut Vec<u64>) {
        if let Some(m) = v.as_object() {
            for (k, child) in m {
                if k == "count"
                    && let Some(n) = child.as_u64()
                {
                    result.push(n)
                } else {
                    counts(child, result)
                }
            }
        }
        if let Some(a) = v.as_array() {
            for child in a {
                counts(child, result)
            }
        }
    }
    let mut sizes = vec![];
    counts(&v, &mut sizes);
    if sizes.is_empty() {
        return Err("Missing index counts".into());
    }
    Ok(sizes.contains(&0))
}
fn origin(value: &str) -> Result<url::Url> {
    let u = url::Url::parse(value).map_err(|_| "Invalid proxy origin")?;
    if u.scheme() != "https"
        || u.host_str().is_none()
        || !u.username().is_empty()
        || u.password().is_some()
        || u.path() != "/"
        || u.query().is_some()
        || u.fragment().is_some()
        || value.trim_end_matches('/') != u.origin().ascii_serialization()
    {
        return Err(
            "Use a canonical HTTPS origin without credentials, path, query or fragment".into(),
        );
    }
    Ok(u)
}

fn validate_sample(body: &[u8], pin: u32) -> Result<()> {
    let v: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| "Proxy returned invalid JSON")?;
    if v["id"].as_u64() != Some(u64::from(pin)) {
        return Err("Proxy returned a different sample pin".into());
    }
    Ok(())
}

async fn probe_once(
    client: &reqwest::Client,
    origin: &url::Url,
    pin: u32,
    revision: &str,
) -> Result<()> {
    let nonce = format!("{:032x}", rand::random::<u128>());
    let expected = release::marker(revision, "primary", &nonce).ok_or("Invalid build revision")?;
    let mut url = origin.clone();
    url.set_path(&format!("/api/pins/{pin}"));
    url.query_pairs_mut().append_pair(release::QUERY, &nonce);
    let mut response = client
        .get(url)
        .header("cache-control", "no-cache, no-store")
        .header("accept", "application/json")
        .send()
        .await
        .map_err(|_| "Proxy request failed")?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(format!(
            "Unexpected proxy HTTP status {}",
            response.status()
        ));
    }
    let mut headers = response.headers().get_all(release::HEADER).iter();
    if headers.next().and_then(|v| v.to_str().ok()) != Some(expected.as_str())
        || headers.next().is_some()
    {
        return Err(
            "Proxy did not return a fresh response from the expected primary release".into(),
        );
    }
    let mut data = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Incomplete proxy response")?
    {
        if data.len() + chunk.len() > 8 * 1024 * 1024 {
            return Err("Proxy sample exceeds 8 MiB".into());
        }
        data.extend_from_slice(&chunk);
    }
    validate_sample(&data, pin)
}

// Multiple fresh connections allow the proxy time to switch away from the
// standby. An intermittent fallback resets the success streak.
async fn confirm(mut probe: impl AsyncFnMut() -> Result<()>, pause: Duration) -> Result<()> {
    let mut consecutive = 0;
    let mut last_error = String::from("No stable proxy response");
    for attempt in 0..6 {
        if attempt > 0 {
            tokio::time::sleep(pause).await
        }
        match probe().await {
            Ok(()) => {
                consecutive += 1;
                if consecutive == 2 {
                    return Ok(());
                }
            }
            Err(err) => {
                consecutive = 0;
                last_error = err;
            }
        }
    }
    Err(format!(
        "{last_error}. Proxy verification failed, leaving app-next running."
    ))
}

fn verify_proxy(t: &Target) -> Result<()> {
    let pin = t.pin.ok_or("Missing sample pin")?;
    let revision = t.image.rsplit_once(':').ok_or("Missing image revision")?.1;
    if !t.apply {
        let origin = t
            .proxy
            .as_ref()
            .map(|u| u.as_str())
            .unwrap_or("https://PUBLIC_HOST/");
        println!(
            "Verify {origin}api/pins/{pin} twice via the primary at revision {revision} before stopping standby"
        );
        return Ok(());
    }
    let origin = t.proxy.as_ref().ok_or("Missing proxy origin")?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let result = rt.block_on(async {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .https_only(true)
            .pool_max_idle_per_host(0)
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|_| "Could not initialize HTTPS probe")?;
        confirm(
            async || probe_once(&client, origin, pin, revision).await,
            Duration::from_secs(2),
        )
        .await
    });
    rt.shutdown_timeout(Duration::from_secs(1));
    result
}

fn deploy(t: &Target, run: impl FnMut(&[&str]) -> Result<String>) -> Result<()> {
    deploy_checked(t, run, verify_proxy)
}
fn deploy_checked(
    t: &Target,
    mut run: impl FnMut(&[&str]) -> Result<String>,
    check: impl FnOnce(&Target) -> Result<()>,
) -> Result<()> {
    run(&["config", "--quiet"])?;
    if t.search {
        run(&["pull", "faiss"])?;
        run(&["up", "--wait", "--no-deps", "--no-build", "-d", "faiss"])?;
        let mut ready = None;
        for i in 0..40 {
            if let Ok(data) = run(&[
                "run",
                "--rm",
                "--no-deps",
                "--entrypoint",
                "wget",
                "tools",
                "-T",
                "5",
                "-qO-",
                "http://faiss:5050/health",
            ]) && let Ok(empty) = empty_index(&data)
            {
                ready = Some(empty);
                break;
            }
            if !t.apply {
                break;
            }
            if i < 39 {
                thread::sleep(Duration::from_secs(3));
            }
        }
        if !t.apply {
            println!("Only if a search space is empty")
        }
        if !t.apply || ready.ok_or("Search health check failed")? {
            run(&[
                "run",
                "--rm",
                "--no-deps",
                "--entrypoint",
                "jobs",
                "tools",
                "search:index:db",
            ])?;
        }
        return Ok(());
    }
    if t.build {
        run(&["build", "app"])?;
    } else {
        run(&["pull", "app", "app-next", "tools"])?;
    }
    let baked = run(&[
        "run",
        "--rm",
        "--no-deps",
        "--entrypoint",
        "cat",
        "tools",
        "/srv/revision",
    ])?;
    if t.apply && t.image.rsplit_once(':').map(|(_, sha)| sha) != Some(baked.trim()) {
        return Err("Image revision is missing or mismatched. Stopped before migrations.".into());
    }
    run(&[
        "run",
        "--rm",
        "--no-deps",
        "--entrypoint",
        "jobs",
        "tools",
        "create:db",
    ])?;
    let sample = format!(
        "http://127.0.0.1:3080/api/pins/{}",
        t.pin.ok_or("Missing pin")?
    );
    for service in ["app-next", "app"] {
        if service == "app" {
            // Stay on the standby until every primary probe succeeds.
            run(&[
                "exec",
                "-T",
                "app-next",
                "wget",
                "-q",
                "-O",
                "/dev/null",
                "-T",
                "10",
                "http://127.0.0.1:3080/health",
            ])?;
        }
        run(&[
            "up",
            "-d",
            "--wait",
            "--wait-timeout",
            "240",
            "--no-build",
            "--no-deps",
            service,
        ])?;
        for url in [
            "http://127.0.0.1:3080/",
            "http://127.0.0.1:3080/api/main",
            sample.as_str(),
        ] {
            run(&[
                "exec",
                "-T",
                service,
                "wget",
                "-q",
                "-O",
                "/dev/null",
                "-T",
                "30",
                url,
            ])?;
        }
    }
    check(t)?;
    run(&["stop", "app-next"])?;
    Ok(())
}
fn execute(t: &Target) -> Result<()> {
    let on = |k| env::var(k).as_deref() == Ok("1");
    require(
        on("DEPLOY_CONFIRMED"),
        on("DEPLOY_ON_VM"),
        on("CHRONOPIN_OFFLINE"),
        t,
    )?;
    if !t.apply {
        println!("Preview for {} with {} in {}", t.context, t.image, t.file);
        return deploy(t, |args| {
            println!("docker compose {}", args.join(" "));
            Ok(String::new())
        });
    }
    if !Path::new(&t.file).is_file() {
        return Err("Missing Compose manifest".into());
    }
    let sha = git(&["rev-parse", "HEAD"])?;
    if sha.len() != 40
        || !t.image.ends_with(&format!(":{sha}"))
        || git(&["branch", "-r", "--contains", &sha])?.is_empty()
        || !git(&["status", "--porcelain"])?.is_empty()
    {
        return Err("Requires a clean checkout of the pushed image revision".into());
    }
    let docker = || {
        let mut c = Command::new("docker");
        c.args(["--context", &t.context]);
        c
    };
    let lock = "chronopin-rust-rollout-lock";
    if !docker()
        .args(["network", "create", "--internal", lock])
        .status()
        .is_ok_and(|s| s.success())
    {
        return Err("Cannot acquire deployment lock. Check for a running rollout.".into());
    }
    let result = deploy(t, |args| {
        let mut cmd = docker();
        cmd.env(if t.search { "FAISS_IMAGE" } else { "APP_IMAGE" }, &t.image)
            .env("CHRONOPIN_REVISION", &sha)
            .args([
                "compose",
                "-f",
                &t.file,
                "--profile",
                "tools",
                "--profile",
                "next",
            ])
            .args(args);
        let output = cmd.output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(format!(
                "Deployment stopped on {}. Check the target before retrying.",
                args.join(" ")
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    });
    let unlocked = docker()
        .args(["network", "rm", lock])
        .status()
        .is_ok_and(|s| s.success());
    result?;
    if !unlocked {
        return Err("Rollout passed, but could not release its lock".into());
    }
    println!("Verified {}", t.image);
    Ok(())
}
fn main() -> ExitCode {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() || args[0] == "--help" {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match parse(&args).and_then(|t| execute(&t)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn target(command: &str) -> Target {
        parse(
            &format!(
                "{command} --context staging --image local/test:{} --pin 12",
                "a".repeat(40)
            )
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>(),
        )
        .unwrap()
    }
    #[test]
    fn safety() {
        let mut t = target("deploy:vm");
        t.proxy = Some(origin("https://example.org").unwrap());
        assert!(!t.apply);
        t.apply = true;
        assert!(require(false, true, false, &t).is_err());
        assert!(require(true, false, false, &t).is_err());
        assert!(require(true, true, true, &t).is_err());
        assert!(require(true, true, false, &t).is_ok());
        assert!(parse(&["deploy".into(), "--image".into(), "example:latest".into()]).is_err());
    }
    #[test]
    fn rollout_order() {
        for kind in ["deploy", "deploy:image", "deploy:vm"] {
            let t = target(kind);
            let mut commands = vec![];
            deploy(&t, |a| {
                commands.push(a.join(" "));
                Ok(String::new())
            })
            .unwrap();
            assert_eq!(commands.last().unwrap(), "stop app-next");
            assert_eq!(commands[1].starts_with("build"), kind == "deploy:vm");
            let step = commands
                .iter()
                .position(|s| s.starts_with("up") && s.ends_with(" app"))
                .unwrap();
            assert!(
                commands[step - 1].contains("app-next") && commands[step - 1].contains("/health")
            );
            for stop in 0..commands.len() - 1 {
                let mut count = 0;
                assert!(
                    deploy(&t, |_| {
                        count += 1;
                        if count == stop + 1 {
                            Err("interrupted".into())
                        } else {
                            Ok(String::new())
                        }
                    })
                    .is_err()
                );
                assert_eq!(count, stop + 1);
            }
        }
    }
    #[test]
    fn search_index_only_when_empty() {
        let mut t = target("deploy:faiss");
        t.apply = true;
        for n in [0, 9] {
            let mut reindex = false;
            deploy(&t, |a| {
                reindex |= a.contains(&"search:index:db");
                Ok(serde_json::json!({"spaces":[{"count":n}]}).to_string())
            })
            .unwrap();
            assert_eq!(reindex, n == 0);
        }
        assert!(empty_index("{}").is_err());
    }

    #[test]
    fn web_apply_requires_explicit_public_origin() {
        let args = format!(
            "deploy:image --context staging --image local/test:{} --pin 12 --apply",
            "a".repeat(40)
        );
        let check = |args: &str| {
            parse(
                &args
                    .split_whitespace()
                    .map(String::from)
                    .collect::<Vec<_>>(),
            )
        };
        assert!(check(&args).is_err());
        for bad in [
            "http://example.org",
            "https://example.org/api",
            "https://example.org?x",
            "https://bob@example.org",
            "https://example.org/#other",
        ] {
            assert!(check(&format!("{args} --proxy {bad}")).is_err());
        }
        assert!(check(&format!("{args} --proxy https://example.org")).is_ok());
    }
    #[test]
    fn incorrect_image_stops_before_migration() {
        let mut t = target("deploy");
        t.apply = true;
        t.proxy = Some(origin("https://example.org").unwrap());
        for actual in [String::new(), "b".repeat(40)] {
            let mut migration = false;
            let result = deploy_checked(
                &t,
                |cmd| {
                    migration |= cmd.contains(&"create:db");
                    Ok(actual.clone())
                },
                |_| panic!("no live check for the wrong image"),
            );
            assert!(result.unwrap_err().contains("revision"));
            assert!(!migration);
        }
    }
    #[test]
    fn proxy_failure_never_stops_standby() {
        let mut t = target("deploy");
        t.proxy = Some(origin("https://example.org").unwrap());
        t.apply = true;
        let commands = std::cell::RefCell::new(Vec::new());
        let result =
            deploy_checked(
                &t,
                |a| {
                    commands.borrow_mut().push(a.join(" "));
                    Ok(if a.last() == Some(&"/srv/revision") {
                        "a".repeat(40)
                    } else {
                        String::new()
                    })
                },
                |_| {
                    assert!(commands.borrow().last().unwrap().contains(
                        "app wget -q -O /dev/null -T 30 http://127.0.0.1:3080/api/pins/12"
                    ));
                    Err("test proxy failure".into())
                },
            );
        assert_eq!(result.unwrap_err(), "test proxy failure");
        assert!(!commands.borrow().iter().any(|c| c.starts_with("stop")));
    }
    #[tokio::test]
    async fn retries_require_two_consecutive_primary_responses() {
        let mut attempts = 0;
        confirm(
            async || {
                attempts += 1;
                if attempts == 2 {
                    Err("standby".into())
                } else {
                    Ok(())
                }
            },
            Duration::ZERO,
        )
        .await
        .unwrap();
        assert_eq!(attempts, 4);
        attempts = 0;
        assert!(
            confirm(
                async || {
                    attempts += 1;
                    if attempts % 2 == 0 {
                        Ok(())
                    } else {
                        Err("wrong revision".into())
                    }
                },
                Duration::ZERO
            )
            .await
            .is_err()
        );
        assert_eq!(attempts, 6);
    }
    #[tokio::test]
    async fn verifies_live_challenge_replica_release_and_pin_on_same_response() {
        use axum::{
            Router,
            extract::{Path, Query},
            routing::get,
        };
        use std::collections::HashMap;
        async fn fixture(
            Path(pin): Path<u32>,
            Query(params): Query<HashMap<String, String>>,
        ) -> impl axum::response::IntoResponse {
            let nonce = &params[release::QUERY];
            let marker = release::marker(
                &"a".repeat(40),
                if pin == 13 { "standby" } else { "primary" },
                if pin == 14 {
                    "0123456789abcdef0123456789abcdef"
                } else {
                    nonce
                },
            )
            .unwrap();
            let data = match pin {
                15 => r#"{"id":999}"#.to_owned(),
                16 => "<html>Sign in</html>".into(),
                _ => serde_json::json!({"id":pin}).to_string(),
            };
            ([(release::HEADER, marker)], data)
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = url::Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        let app = Router::new().route("/api/pins/{pin}", get(fixture));
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        probe_once(&client, &base, 12, &"a".repeat(40))
            .await
            .unwrap();
        assert!(
            probe_once(&client, &base, 12, &"b".repeat(40))
                .await
                .is_err()
        );
        for pin in 13..=16 {
            assert!(
                probe_once(&client, &base, pin, &"a".repeat(40))
                    .await
                    .is_err()
            );
        }
        task.abort();
    }
}

// Run from a trusted operator checkout, never inside the web container.
// The dry run is pure. Only --apply can connect to a Docker context.
use std::{
    env,
    path::Path,
    process::{Command, ExitCode},
    thread,
    time::Duration,
};
#[path = "rollout/proxy.rs"]
mod proxy;
#[path = "../release.rs"]
mod release;
#[cfg(test)]
#[path = "rollout/tests.rs"]
mod tests;

use proxy::{origin, verify_proxy};

type Result<T> = std::result::Result<T, String>;
type Runner<'a> = dyn FnMut(&[&str]) -> Result<String> + 'a;

const LOCK: &str = "chronopin-rust-rollout-lock";
const LOCAL_ORIGIN: &str = "http://127.0.0.1:3080";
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

fn validate_image(image: &str) -> Result<()> {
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
    Ok(())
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
    validate_image(&image)?;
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

fn tools(run: &mut Runner<'_>, entrypoint: &str, args: &[&str]) -> Result<String> {
    let mut command = vec![
        "run",
        "--rm",
        "--no-deps",
        "--entrypoint",
        entrypoint,
        "tools",
    ];
    command.extend_from_slice(args);
    run(&command)
}

fn deploy_search(run: &mut Runner<'_>, apply: bool) -> Result<()> {
    run(&["pull", "faiss"])?;
    run(&["up", "--wait", "--no-deps", "--no-build", "-d", "faiss"])?;
    for attempt in 0..40 {
        if attempt > 0 {
            thread::sleep(Duration::from_secs(3));
        }
        let result = tools(
            run,
            "wget",
            &["-T", "5", "-qO-", "http://faiss:5050/health"],
        );
        if !apply {
            println!("Only if a search space is empty");
        } else {
            match result.and_then(|data| empty_index(&data)) {
                Err(_) => continue,
                Ok(false) => return Ok(()),
                Ok(true) => {}
            }
        }
        tools(run, "jobs", &["search:index:db"])?;
        return Ok(());
    }
    Err("Search health check failed".into())
}

fn prepare_web(t: &Target, run: &mut Runner<'_>) -> Result<()> {
    if t.build {
        run(&["build", "app"])?;
    } else {
        run(&["pull", "app", "app-next", "tools"])?;
    }
    let baked = tools(run, "cat", &["/srv/revision"])?;
    if t.apply && t.image.rsplit_once(':').map(|(_, sha)| sha) != Some(baked.trim()) {
        return Err("Image revision is missing or mismatched. Stopped before migrations.".into());
    }
    tools(run, "jobs", &["create:db"])?;
    Ok(())
}

fn local_probe(run: &mut Runner<'_>, service: &str, path: &str, timeout: &str) -> Result<()> {
    let url = format!("{LOCAL_ORIGIN}{path}");
    run(&[
        "exec",
        "-T",
        service,
        "wget",
        "-q",
        "-O",
        "/dev/null",
        "-T",
        timeout,
        &url,
    ])?;
    Ok(())
}

fn start_web(run: &mut Runner<'_>, service: &str, sample: &str) -> Result<()> {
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
    for path in ["/", "/api/main", sample] {
        local_probe(run, service, path, "30")?;
    }
    Ok(())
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
        return deploy_search(&mut run, t.apply);
    }

    prepare_web(t, &mut run)?;
    let sample = format!("/api/pins/{}", t.pin.ok_or("Missing pin")?);
    start_web(&mut run, "app-next", &sample)?;
    local_probe(&mut run, "app-next", "/health", "10")?;
    start_web(&mut run, "app", &sample)?;

    // Any failed probe leaves the standby available to the proxy.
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
    let sha = checkout_revision(t)?;
    if !docker(t)
        .args(["network", "create", "--internal", LOCK])
        .status()
        .is_ok_and(|s| s.success())
    {
        return Err("Cannot acquire deployment lock. Check for a running rollout.".into());
    }
    // Capture the result first so an error still releases the deployment lock.
    let result = deploy(t, |args| compose(t, &sha, args));
    let unlocked = docker(t)
        .args(["network", "rm", LOCK])
        .status()
        .is_ok_and(|s| s.success());
    result?;
    if !unlocked {
        return Err("Rollout passed, but could not release its lock".into());
    }
    println!("Verified {}", t.image);
    Ok(())
}

fn checkout_revision(t: &Target) -> Result<String> {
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
    Ok(sha)
}

fn docker(t: &Target) -> Command {
    let mut cmd = Command::new("docker");
    cmd.args(["--context", &t.context]);
    cmd
}

fn compose(t: &Target, sha: &str, args: &[&str]) -> Result<String> {
    let mut cmd = docker(t);
    cmd.env(if t.search { "FAISS_IMAGE" } else { "APP_IMAGE" }, &t.image)
        .env("CHRONOPIN_REVISION", sha)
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

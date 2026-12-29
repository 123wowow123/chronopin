// Run from a trusted operator checkout, never inside the web container.
// The dry run is pure. Only --apply can connect to a Docker context.
use std::{
    env,
    path::Path,
    process::{Command, ExitCode},
    thread,
    time::Duration,
};
type Result<T> = std::result::Result<T, String>;
const USAGE: &str = "rollout deploy|deploy:image|deploy:vm|deploy:faiss --context NAME --image REPOSITORY:COMMIT [--pin ID] [--file FILE] [--apply]";
#[derive(Debug)]
struct Target {
    context: String,
    image: String,
    file: String,
    pin: Option<u32>,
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
        if !matches!(key.as_str(), "--context" | "--image" | "--file" | "--pin") {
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
    Ok(Target {
        context,
        image,
        file,
        pin,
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
fn deploy(t: &Target, mut run: impl FnMut(&[&str]) -> Result<String>) -> Result<()> {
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
}

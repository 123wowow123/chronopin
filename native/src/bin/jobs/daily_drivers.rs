use super::*;
use std::process::{Command, Stdio};

type Output = Result<(String, Value)>;

pub(super) async fn drive(
    db: &mut Client,
    root: &Path,
    id: i32,
    driver: &str,
    auto: bool,
    prompt: &str,
) -> Output {
    if driver == "api" {
        let result = api(db, root, id, prompt).await;
        if !auto
            || !result
                .as_ref()
                .is_err_and(|e| e.to_string().starts_with("Unavailable:"))
        {
            return result;
        }
        db.execute(
            r#"UPDATE "JobRun" SET driver='session' WHERE id=$1 AND status='running'"#,
            &[&id],
        )
        .await?;
    }
    session(root, id, prompt)
}

fn session(root: &Path, id: i32, prompt: &str) -> Output {
    let binary = env::var_os("CLAUDE_CODE_BIN").unwrap_or_else(|| "claude".into());
    let config = mcp_config(root, &["--run".into(), id.to_string()])?;
    let mut child = Command::new(binary)
        .current_dir(root)
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("ANTHROPIC_AUTH_TOKEN")
        .args([
            "-p",
            "--output-format",
            "json",
            "--mcp-config",
            &config.to_string(),
            "--strict-mcp-config",
            "--allowedTools",
            "mcp__chronopin",
            "WebSearch",
            "WebFetch",
            "--disallowedTools",
            "Bash",
            "Edit",
            "Write",
            "NotebookEdit",
            "--permission-mode",
            "dontAsk",
            "--no-session-persistence",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("Unavailable: Claude Code executable ({e})"))?;
    let mut stdout = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes)?;
        Ok::<_, std::io::Error>(bytes)
    });
    if let Err(e) = child.stdin.take().unwrap().write_all(prompt.as_bytes()) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e.into());
    }
    let started = std::time::Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if started.elapsed() > Duration::from_secs(10500) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Session timeout".into());
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    let bytes = reader.join().map_err(|_| "Session output unavailable")??;
    let reply: Value = serde_json::from_slice(&bytes)?;
    let text = reply["result"].as_str().unwrap_or("");
    if !status.success() || reply["is_error"] == true || text.trim().is_empty() {
        return Err(format!("Session failed: {}", cut(text, 1000)).into());
    }
    Ok((
        text.to_owned(),
        json!({"usage":reply["usage"],"estimatedUsd":reply["total_cost_usd"],"turns":reply["num_turns"]}),
    ))
}

#[derive(Default)]
struct Usage {
    input: u64,
    output: u64,
    read: u64,
    written: u64,
    searches: u64,
    fetches: u64,
    turns: u64,
}
impl Usage {
    fn add(&mut self, u: &Value) {
        self.turns += 1;
        self.input += u["input_tokens"].as_u64().unwrap_or(0);
        self.output += u["output_tokens"].as_u64().unwrap_or(0);
        self.read += u["cache_read_input_tokens"].as_u64().unwrap_or(0);
        self.written += u["cache_creation_input_tokens"].as_u64().unwrap_or(0);
        self.searches += u["server_tool_use"]["web_search_requests"]
            .as_u64()
            .unwrap_or(0);
        self.fetches += u["server_tool_use"]["web_fetch_requests"]
            .as_u64()
            .unwrap_or(0);
    }
    fn cost(&self) -> f64 {
        (self.input as f64 * 5.
            + self.output as f64 * 25.
            + self.read as f64 * 0.5
            + self.written as f64 * 6.25)
            / 1e6
            + self.searches as f64 * 0.01
    }
}

async fn api(db: &mut Client, root: &Path, id: i32, prompt: &str) -> Output {
    let key =
        env::var("ANTHROPIC_API_KEY").map_err(|_| "Unavailable: missing ANTHROPIC_API_KEY")?;
    let model = env::var("JOBS_MODEL").unwrap_or_else(|_| "claude-opus-5".into());
    let max = env::var("JOBS_MAX_USD").map_or(Ok(20.), |s| s.parse::<f64>())?;
    if !max.is_finite() || max <= 0. {
        return Err("Invalid JOBS_MAX_USD".into());
    }
    let mut specs=tools::tools(false).into_iter().map(|s|json!({"name":s["name"],"description":s["description"],"input_schema":s["inputSchema"]})).collect::<Vec<_>>();
    specs.push(json!({"type":"web_search_20260209","name":"web_search","max_uses":60}));
    specs.push(json!({"type":"web_fetch_20260209","name":"web_fetch","max_uses":120}));
    let mut messages = vec![json!({"role":"user","content":prompt})];
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(480))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let mut totals = Usage::default();
    let mut report = String::new();
    let started = std::time::Instant::now();
    loop {
        if totals.turns >= 150
            || totals.cost() >= max
            || started.elapsed() > Duration::from_secs(10000)
        {
            return Err("Run reached the time, turn or estimated spending limit".into());
        }
        let reply = client
            .post("https://api.anthropic.com/v1/messages")
            .header("x-api-key", &key)
            .header("anthropic-version", "2023-06-01")
            .json(&json!({"model":model,"messages":messages,"tools":specs,"max_tokens":8192}))
            .send()
            .await?;
        let status = reply.status();
        let reply = reply.json::<Value>().await?;
        if !status.is_success() {
            let msg = reply["error"]["message"]
                .as_str()
                .unwrap_or("Messages API error");
            let unavailable = totals.turns == 0
                && (matches!(status.as_u16(), 401 | 403)
                    || msg.to_lowercase().contains("credit balance"));
            return Err(format!(
                "{}HTTP {status}: {}",
                if unavailable { "Unavailable: " } else { "" },
                cut(msg, 1000)
            )
            .into());
        }
        totals.add(&reply["usage"]);
        let content = reply["content"].as_array().ok_or("No response content")?;
        let text = content
            .iter()
            .filter_map(|part| part["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n");
        if !text.trim().is_empty() {
            report = text;
        }
        let reason = reply["stop_reason"].as_str().unwrap_or("");
        if reason == "max_tokens" {
            let kept = content
                .iter()
                .filter(|b| b["type"] != "tool_use")
                .collect::<Vec<_>>();
            if kept.is_empty() {
                return Err("Tool input exceeded token limit".into());
            }
            messages.push(json!({"role":"assistant","content":kept}));
            messages.push(json!({"role":"user","content":"Continue after the token limit."}));
            continue;
        }
        messages.push(json!({"role":"assistant","content":content}));
        match reason {
            "pause_turn" => continue,
            "end_turn" if !report.trim().is_empty() => break,
            "tool_use" => {}
            _ => return Err(format!("Messages API stopped: {reason}").into()),
        }
        let mut results = vec![];
        for block in content.iter().filter(|b| b["type"] == "tool_use") {
            let (text, error) = tool_text(
                tools::call(db, root, id, tools::string(block, "name")?, &block["input"]).await,
            );
            results.push(json!({"type":"tool_result","tool_use_id":block["id"],"content":text,"is_error":error}));
        }
        if results.is_empty() {
            return Err("No tool calls".into());
        }
        messages.push(json!({"role":"user","content":results}));
    }
    Ok((
        report,
        json!({"model":model,"turns":totals.turns,"input":totals.input,"output":totals.output,"cacheRead":totals.read,"cacheWrite":totals.written,"searches":totals.searches,"fetches":totals.fetches,"estimatedUsd":totals.cost()}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accounting() {
        let mut u = Usage::default();
        u.add(&json!({"input_tokens":1000000,"server_tool_use":{"web_search_requests":2}}));
        u.add(&json!({"output_tokens":1000000}));
        assert_eq!(u.turns, 2);
        assert!((u.cost() - 30.02).abs() < 1e-8);
    }
}

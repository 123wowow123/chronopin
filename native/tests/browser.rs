// Run only against disposable localhost servers. Chrome uses a temporary
// profile and a private pipe. Never connect to an existing browser session.
#![cfg(unix)]
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
struct Chrome {
    child: Child,
    io: BufReader<UnixStream>,
    dir: PathBuf,
    id: u64,
    session: Option<String>,
    base: String,
    errors: Vec<Value>,
    status: Option<u64>,
}
impl Drop for Chrome {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}
impl Chrome {
    fn launch(port: u16) -> Result<Self> {
        let path = env::var_os("CHROME").unwrap_or_else(|| {
            if cfg!(target_os = "macos") {
                "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
            } else {
                "chromium"
            }
            .into()
        });
        let (parent, child) = UnixStream::pair()?;
        parent.set_read_timeout(Some(Duration::from_secs(20)))?;
        parent.set_write_timeout(Some(Duration::from_secs(10)))?;
        let dir = env::temp_dir().join(format!(
            "chronopin-browser-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir(&dir)?;
        // Pass Chrome descriptors 3 and 4 using standard shell redirection.
        let child = Command::new("sh")
            .args([
                "-c",
                r#"exec "$@" 3<&0 4>&1 </dev/null >/dev/null"#,
                "chrome",
            ])
            .arg(path)
            .args([
                "--headless",
                "--remote-debugging-pipe",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-sync",
                "--disable-background-networking",
                "--disable-component-update",
                "--disable-extensions",
                "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1",
            ])
            .arg(format!("--user-data-dir={}", dir.display()))
            .arg("about:blank")
            .stdin(Stdio::from(OwnedFd::from(child.try_clone()?)))
            .stdout(Stdio::from(OwnedFd::from(child)))
            .spawn()?;
        let mut c = Self {
            child,
            dir,
            io: BufReader::new(parent),
            id: 0,
            base: format!("http://127.0.0.1:{port}/"),
            errors: vec![],
            session: None,
            status: None,
        };
        let target = c.call("Target.createTarget", json!({"url":"about:blank"}))?;
        let attached = c.call(
            "Target.attachToTarget",
            json!({"targetId":target["targetId"],"flatten":true}),
        )?;
        c.session = Some(
            attached["sessionId"]
                .as_str()
                .ok_or("Missing CDP session")?
                .into(),
        );
        for m in [
            "Runtime.enable",
            "Network.enable",
            "Fetch.enable",
            "Page.enable",
        ] {
            c.call(m, json!({}))?;
        }
        c.call("Emulation.setTimezoneOverride", json!({"timezoneId":"UTC"}))?;
        c.resize(1280, 800)?;
        c.call("Page.navigate", json!({"url":c.base}))?;
        Ok(c)
    }
    fn send(&mut self, method: &str, params: Value) -> Result<u64> {
        self.id += 1;
        let mut req = json!({"id":self.id,"method":method,"params":params});
        if let Some(s) = &self.session {
            req["sessionId"] = json!(s);
        }
        let out = self.io.get_mut();
        serde_json::to_writer(&mut *out, &req)?;
        out.write_all(&[0])?;
        Ok(self.id)
    }
    fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.send(method, params)?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(30) {
            let mut buf = vec![];
            if self.io.read_until(0, &mut buf)? == 0 {
                return Err("Chrome exited".into());
            }
            buf.pop();
            let mut msg: Value = serde_json::from_slice(&buf)?;
            if msg["id"] == id {
                if let Some(e) = msg.get("error") {
                    return Err(format!("{method}: {e}").into());
                }
                return Ok(msg["result"].take());
            }
            let p = &msg["params"];
            match msg["method"].as_str() {
                Some("Fetch.requestPaused") => {
                    let r = &p["request"];
                    let allowed = r["url"].as_str().is_some_and(|u| u.starts_with(&self.base))
                        && r["method"] == "GET"
                        && !matches!(p["resourceType"].as_str(), Some("Image" | "Media"));
                    if allowed {
                        self.send("Fetch.continueRequest", json!({"requestId":p["requestId"]}))?;
                    } else {
                        self.send(
                            "Fetch.failRequest",
                            json!({"requestId":p["requestId"],"errorReason":"BlockedByClient"}),
                        )?;
                    }
                }
                Some("Runtime.exceptionThrown") => {
                    self.errors.push(p["exceptionDetails"]["text"].clone())
                }
                Some("Network.responseReceived") if p["type"] == "Document" => {
                    self.status = p["response"]["status"].as_f64().map(|s| s as u64)
                }
                _ => {}
            }
        }
        Err(format!("Timeout in {method}").into())
    }
    fn eval(&mut self, js: &str) -> Result<Value> {
        let mut result = self.call(
            "Runtime.evaluate",
            json!({"expression":js,"awaitPromise":true,"returnByValue":true}),
        )?;
        if let Some(e) = result.get("exceptionDetails") {
            return Err(format!("Browser evaluation failed: {}", e["text"]).into());
        }
        Ok(result["result"]["value"].take())
    }
    fn wait(&mut self, condition: &str) -> Result<()> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            if self.eval(condition)? == true {
                return Ok(());
            }
            sleep(Duration::from_millis(50));
        }
        Err(format!("Timed out waiting for {condition}").into())
    }
    fn resize(&mut self, width: i32, height: i32) -> Result<()> {
        self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({"width":width,"height":height,"deviceScaleFactor":1,"mobile":false}),
        )?;
        Ok(())
    }
    fn snapshot(&mut self) -> Result<Value> {
        self.eval(r#"({anchors:document.querySelectorAll('[id^="pin-"][data-start]').length,articles:document.querySelectorAll('[data-day] article').length,nodes:document.getElementsByTagName('*').length,end:[...document.querySelectorAll('[data-day]')].at(-1)?.dataset.day})"#)
    }
}
#[test]
#[ignore = "requires CHRONOPIN_BENCH_PORTS, Chrome and populated local servers"]
fn timeline_browser() -> Result<()> {
    let mut reference = None;
    for port in env::var("CHRONOPIN_BENCH_PORTS")?.split(',') {
        let port = port.parse::<u16>()?;
        let mut c = Chrome::launch(port)?;
        c.wait("!!document.querySelector('[data-day] article')")?;
        assert_eq!(c.status, Some(200));
        sleep(Duration::from_millis(1800));
        let initial = c.snapshot()?;
        let first = c.eval(r#"document.querySelector('[id^="pin-"][data-start]').id"#)?;
        for _ in 0..8 {
            let before = c.snapshot()?;
            c.eval("scrollTo(0,document.documentElement.scrollHeight)")?;
            c.wait(&format!(
                "[...document.querySelectorAll('[data-day]')].at(-1)?.dataset.day !== {}",
                before["end"]
            ))?;
            sleep(Duration::from_millis(350));
        }
        sleep(Duration::from_millis(600));
        let mut deep = c.snapshot()?;
        let ids=c.eval(r#"[...document.querySelectorAll('[id^="pin-"][data-start]')].filter(el=>el.getClientRects().length>0).map(el=>el.id)"#)?;
        deep["inLayout"] = json!(ids.as_array().unwrap().len());
        assert_eq!(
            reference.get_or_insert_with(|| ids.clone()),
            &ids,
            "Different card membership or order"
        );
        let frames=c.eval(r#"(async()=>{const next=()=>new Promise(resolve=>requestAnimationFrame(resolve));const times=[];let last=await next();for(let step=0;step<120;step++){scrollBy(0,-120);const now=await next();times.push(now-last);last=now;}times.sort((a,b)=>a-b);return {p95:+times[113].toFixed(1),over33ms:times.filter(t=>t>33.34).length};})()"#)?;
        c.call("HeapProfiler.collectGarbage", json!({}))?;
        let heap = c.call("Runtime.getHeapUsage", json!({}))?["usedSize"]
            .as_f64()
            .unwrap()
            / 1048576.;
        c.eval(&format!(
            "document.getElementById({first}).scrollIntoView({{block:'center'}})"
        ))?;
        c.wait(&format!(
            "!!document.getElementById({first})?.querySelector('article')?.getClientRects().length"
        ))?;
        c.resize(1600, 900)?;
        sleep(Duration::from_millis(500));
        let wide = c.snapshot()?;
        c.resize(390, 844)?;
        sleep(Duration::from_millis(500));
        c.wait("[...document.querySelectorAll('[data-day] article')].some(el=>{const r=el.getBoundingClientRect();return r.width && r.top<innerHeight && r.bottom>0})")?;
        println!(
            "{}",
            json!({"port":port,"initial":initial,"deep":deep,"frames":frames,"heapMiB":(heap*10.).round()/10.,"wide":wide,"errors":c.errors})
        );
        assert!(c.errors.is_empty());
    }
    Ok(())
}

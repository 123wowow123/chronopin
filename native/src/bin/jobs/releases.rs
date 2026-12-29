use regex::Regex;
use std::sync::LazyLock;

pub(crate) type Version = (u32, u32);
pub(crate) type Release = (String, Version);

// The first release determines a pin's own line. All releases it names
// are eligible as predecessors, using the highest version of each line.
pub(crate) fn releases(title: &str) -> Vec<Release> {
    static RX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?x)\b(?:
        claude[-\x20](?P<reverse>[0-9]+(?:\.[0-9]+)?)[-\x20](?P<tier>opus|sonnet|haiku)\b
        |(?P<fixed>gpt-oss|command[-\x20][ar]|trinity[-\x20](?:large|mini|nano)|happy[-\x20]?wan|ministral[-\x20]?[0-9]+b)\b
        |(?P<gpt>gpt)[-\x20]?(?P<gv>[0-9]+(?:\.[0-9]+)?)o?(?P<variants>(?:[-\x20](?:mini|nano|pro|instant|thinking|codex|max|sol|turbo))*)\b
        |(?P<o>o)(?P<ov>[0-9])(?:[-\x20](?P<ot>mini|pro|preview))?\b
        |gemini[-\x20](?P<gem>[0-9]+(?:\.[0-9]+)?)(?:[-\x20](?P<gt>pro|flash-lite|flash|ultra|nano|live))?\b
        |(?P<family>claude[-\x20](?:opus|sonnet|haiku|fable|mythos)|fable|mythos|mistral[-\x20](?:small|medium|large)|solar[-\x20]pro|gpt[-\x20]image|composer|llama|grok|deepseek[-\x20]?[vr]|qwen|glm|kimi[-\x20]?k|minimax[-\x20]?m|gemma|mimo[-\x20]?v|granite|phi|step|ministral|veo|imagen|lyria|sora|wan|kling|seedance|grok[-\x20]imagine(?:[-\x20]video)?[-\x20]?v?|gemini[-\x20]omni|hailuo|runway[-\x20]gen|luma[-\x20]ray|pixverse[-\x20]?v?|skyreels[-\x20]?v?|happyhorse|nemotron|falcon|olmo|ernie|muse[-\x20]spark)[-\x20]?(?P<ver>[0-9]+(?:\.[0-9]+)?)
        |(?P<muse>muse[-\x20]spark)\b
    )").unwrap()
    });
    let text = title.to_lowercase().replace(['‐', '‑', '‒', '–'], "-");
    RX.captures_iter(&text)
        .filter_map(|c| {
            let mut line;
            let version;
            if let Some(f) = c.name("fixed") {
                let key = f.as_str().replace('-', " ");
                return Some(match key.as_str() {
                    "command r" => ("command".into(), (1, 0)),
                    "command a" => ("command".into(), (2, 0)),
                    "happywan" | "happy wan" => ("wan".into(), (4, 0)),
                    _ if key.starts_with("ministral") => ("ministral".into(), (0, 0)),
                    _ => (key, (0, 0)),
                });
            } else if c.name("muse").is_some() {
                return Some(("muse spark".into(), (0, 0)));
            } else if let Some(v) = c.name("reverse") {
                line = format!("claude {}", &c["tier"]);
                version = v.as_str();
            } else if let Some(v) = c.name("gv") {
                line = "gpt".to_owned();
                for term in c["variants"]
                    .split(['-', ' '])
                    .filter(|x| !matches!(*x, "" | "thinking" | "sol"))
                {
                    line.push(' ');
                    line.push_str(term);
                }
                version = v.as_str();
            } else if c.name("gem").is_some() || c.name("o").is_some() {
                let (base, key, tier) = if c.name("gem").is_some() {
                    ("gemini", "gem", "gt")
                } else {
                    ("o", "ov", "ot")
                };
                line = base.to_owned();
                if let Some(t) = c.name(tier) {
                    line.push(' ');
                    line.push_str(t.as_str());
                }
                version = &c[key];
            } else {
                line = c["family"].replace('-', " ").trim().to_owned();
                for base in [
                    "kimi",
                    "minimax",
                    "mimo",
                    "grok imagine",
                    "pixverse",
                    "skyreels",
                ] {
                    if line.starts_with(base) {
                        line = base.to_owned();
                        break;
                    }
                }
                if line == "deepseekv" || line == "deepseekr" {
                    line.insert(8, ' ');
                }
                if matches!(line.as_str(), "fable" | "mythos") {
                    line = format!("claude {line}");
                }
                version = &c["ver"];
            }
            let (major, minor) = version.split_once('.').unwrap_or((version, "0"));
            Some((line, (major.parse().ok()?, minor.parse().ok()?)))
        })
        .collect()
}

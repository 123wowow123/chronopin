//! Offline reciprocal title/tag scan over a pair of PostgreSQL COPY text exports.
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    env,
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, BufWriter, Write},
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Pair = (i64, i64, usize, Vec<String>, Vec<String>);
type Pins = BTreeMap<i64, String>;

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn candidate(tag: &str, count: usize) -> bool {
    (2..=10).contains(&count)
        && tag.chars().count() >= 6
        && tag.chars().any(|c| c.is_alphabetic() || c == '_')
        && !matches!(
            tag,
            "thread" | "predicted" | "rumor" | "kalshi" | "polymarket" | "prediction market"
        )
}

// Only look up tags that share a prefix with a possible start position. Each
// candidate still gets an exact literal match, including punctuation and spaces.
fn prefix(input: &str) -> Option<[char; 3]> {
    let mut it = input.chars();
    Some([it.next()?, it.next()?, it.next()?])
}

fn scan(pins: impl BufRead, tags: impl BufRead) -> Result<(Pins, Vec<Pair>)> {
    let mut titles = Pins::new();
    for (line, raw) in pins.lines().enumerate() {
        let raw = raw?;
        let mut parts = raw.splitn(4, '\t');
        let id = parts
            .next()
            .unwrap_or_default()
            .parse::<i64>()
            .map_err(|_| format!("pins.tsv:{} invalid id", line + 1))?;
        parts.next();
        let title = parts.next().unwrap_or_default();
        if parts.next().is_none() || titles.insert(id, title.to_owned()).is_some() {
            return Err(format!("pins.tsv:{} missing fields or duplicate id", line + 1).into());
        }
    }
    let mut by_tag = HashMap::<String, BTreeSet<i64>>::new();
    let mut by_pin = HashMap::<i64, BTreeSet<String>>::new();
    for (line, raw) in tags.lines().enumerate() {
        let raw = raw?;
        let (key, tag) = raw
            .split_once('\t')
            .ok_or_else(|| format!("tags.tsv:{} missing tag", line + 1))?;
        let id = key
            .parse::<i64>()
            .map_err(|_| format!("tags.tsv:{} invalid id", line + 1))?;
        if titles.contains_key(&id) {
            let tag = tag.to_lowercase();
            by_pin.entry(id).or_default().insert(tag.clone());
            by_tag.entry(tag).or_default().insert(id);
        }
    }
    let mut starts = HashMap::<[char; 3], Vec<(&str, &BTreeSet<i64>)>>::new();
    for (tag, ids) in &by_tag {
        if candidate(tag, ids.len()) {
            starts
                .entry(prefix(tag).unwrap())
                .or_default()
                .push((tag, ids));
        }
    }
    let mut mentions = BTreeMap::<(i64, i64), BTreeSet<&str>>::new();
    for (&a, title) in &titles {
        // A pin with no tags cannot be mentioned in return.
        if !by_pin.contains_key(&a) {
            continue;
        }
        let title = title.to_lowercase();
        let mut prev_word = false;
        for (i, c) in title.char_indices() {
            let possible = !prev_word;
            prev_word = word(c);
            if !possible {
                continue;
            }
            let tail = &title[i..];
            let Some(prefix) = prefix(tail) else { break };
            let Some(bucket) = starts.get(&prefix) else {
                continue;
            };
            for &(tag, ids) in bucket {
                let Some(rest) = tail.strip_prefix(tag) else {
                    continue;
                };
                if rest.starts_with(word) || ids.contains(&a) {
                    continue;
                }
                for &b in ids {
                    mentions.entry((a, b)).or_default().insert(tag);
                }
            }
        }
    }
    let mut pairs = vec![];
    for (&(a, b), forward) in &mentions {
        if a >= b {
            continue;
        }
        let Some(reverse) = mentions.get(&(b, a)) else {
            continue;
        };
        let shared = by_pin[&a].intersection(&by_pin[&b]).take(2).count();
        if shared < 2 {
            pairs.push((
                a,
                b,
                shared,
                forward.iter().map(|s| s.to_string()).collect(),
                reverse.iter().map(|s| s.to_string()).collect(),
            ));
        }
    }
    Ok((titles, pairs))
}

fn save(dir: &Path, pairs: &[Pair]) -> Result<()> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let tmp = dir.join(format!(".pairs2-{}.tmp", std::process::id()));
    let mut out = BufWriter::new(opts.open(&tmp)?);
    let result = (|| -> Result<()> {
        serde_json::to_writer(&mut out, pairs)?;
        out.flush()?;
        drop(out);
        fs::rename(&tmp, dir.join("pairs2.json"))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let path = args.next().unwrap_or_else(|| ".".into());
    let usage = "Usage: scan_mentions [DIR]\nRead pins.tsv and tags.tsv locally and replace pairs2.json in DIR.";
    if path == "--help" || path == "-h" {
        println!("{usage}");
        return Ok(());
    }
    if args.next().is_some() {
        return Err(usage.into());
    }
    let dir = Path::new(&path);
    let (titles, pairs) = scan(
        BufReader::new(File::open(dir.join("pins.tsv"))?),
        BufReader::new(File::open(dir.join("tags.tsv"))?),
    )?;
    save(dir, &pairs)?;
    let mut out = io::stdout().lock();
    writeln!(out, "{}", pairs.len())?;
    let short = |id: &i64| titles[id].chars().take(55).collect::<String>();
    for (a, b, n, x, y) in pairs {
        writeln!(
            out,
            "{n} {a} {} | {b} {} | {:?} {:?}",
            short(&a),
            short(&b),
            &x[..x.len().min(2)],
            &y[..y.len().min(2)]
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const PINS: &str =
        "2\t0\tMeet the FALCONS!\t\n1\t0\tStade (Étoile) and ÉTOILE\t\n3\t0\tArchive\t\n";
    const TAGS: &str =
        "1\tFalcons\n1\tFalcons\n2\tÉtoile\n3\tFalcons\n3\tÉtoile\n1\tSports\n2\tSPORTS\n";
    #[test]
    fn reciprocal_in_id_order() {
        let (_, pairs) = scan(PINS.as_bytes(), TAGS.as_bytes()).unwrap();
        assert_eq!(
            serde_json::to_string(&pairs).unwrap(),
            r#"[[1,2,1,["étoile"],["falcons"]]]"#
        );
        let more = format!("{TAGS}1\tExtra\n2\tExtra\n");
        assert!(scan(PINS.as_bytes(), more.as_bytes()).unwrap().1.is_empty());
    }
    #[test]
    fn boundaries_and_scope() {
        for bad in ["Falcons2", "_falcons", "éFalcons", "Other"] {
            let pins = PINS.replace("FALCONS", bad);
            assert!(scan(pins.as_bytes(), TAGS.as_bytes()).unwrap().1.is_empty());
        }
        let tags = TAGS.replace("3\tFalcons", "99\tFalcons");
        assert!(scan(PINS.as_bytes(), tags.as_bytes()).unwrap().1.is_empty());
        assert!(scan(b"bad".as_slice(), TAGS.as_bytes()).is_err());
        assert!(scan(PINS.as_bytes(), b"bad".as_slice()).is_err());
    }
    #[test]
    fn frequency_and_noise() {
        for bad in [
            "thread",
            "predicted",
            "kalshi",
            "polymarket",
            "prediction market",
            "1234.56",
            "short",
        ] {
            assert!(!candidate(bad, 2));
        }
        for n in [1, 11] {
            assert!(!candidate("alpha+", n));
        }
        for n in [2, 10] {
            assert!(candidate("alpha+", n));
        }
    }
}

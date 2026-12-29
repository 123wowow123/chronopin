use super::*;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
static ALIASES: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("sweep_aliases.json")).unwrap());
struct Name {
    full: String,
    last: String,
    first: Vec<String>,
}
fn parts(name: &str) -> Name {
    static QUOTES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"["“”]([^"“”]+)["“”]"#).unwrap());
    let folded = name
        .nfd()
        .filter(|c| !is_combining_mark(*c) && !"'‘’ʻ`´".contains(*c))
        .collect::<String>()
        .to_lowercase()
        .replace(['.', ','], " ");
    let clear = QUOTES.replace_all(&folded, " ");
    let words = clear
        .split_whitespace()
        .filter(|t| !matches!(*t, "jr" | "sr" | "ii" | "iii" | "iv" | "v"))
        .collect::<Vec<_>>();
    let mut first = vec![];
    if let Some(head) = words.first() {
        first.push(head.to_string())
    }
    first.extend(
        QUOTES
            .captures_iter(&folded)
            .map(|m| {
                m[1].chars()
                    .filter(|c| c.is_ascii_lowercase())
                    .collect::<String>()
            })
            .filter(|s| !s.is_empty()),
    );
    for n in &mut first {
        if let Some(c) = ALIASES["NICK"][n.as_str()].as_str() {
            *n = c.to_string()
        }
    }
    Name {
        full: words.join(" "),
        last: words.last().copied().unwrap_or_default().into(),
        first,
    }
}
fn same(a: &Name, b: &Name) -> bool {
    !a.last.is_empty()
        && a.last == b.last
        && a.first.iter().any(|x| {
            b.first.iter().any(|y| {
                let n = x.chars().count().min(y.chars().count());
                x == y || ((n == 1 || n >= 3) && (x.starts_with(y) || y.starts_with(x)))
            })
        })
}
#[derive(Default)]
struct Found {
    lists: Vec<String>,
    keys: BTreeSet<(String, String)>,
    matters: Vec<Value>,
    open: usize,
}
impl Found {
    fn record(&mut self, list: &str, mut m: Value) {
        if !self.lists.iter().any(|item| item == list) {
            self.lists.push(list.to_string());
        }
        let status = m["status"].as_str().unwrap_or_default();
        if !(matches!(
            status,
            "convicted"
                | "pleaded-guilty"
                | "acquitted"
                | "dismissed"
                | "closed-no-action"
                | "settled"
                | "found-liable"
                | "sanctioned"
                | "findings-issued"
                | "pardoned"
                | "overturned"
        ) || (status == "charged" && list == "doj"))
        {
            self.open += 1;
            return;
        }
        let title = m["title"].as_str().unwrap_or_default().to_owned();
        let url = m["sourceUrl"].as_str().unwrap_or_default().to_owned();
        if !self.keys.insert((url, title.clone())) {
            return;
        }
        let summary = m["summary"].as_str().unwrap_or_default().trim();
        if !summary.is_empty()
            && [
                "statement",
                "report",
                "notice",
                "committee",
                "press release",
                "in the matter",
            ]
            .iter()
            .any(|p| title.to_lowercase().starts_with(p))
        {
            let lead = if summary.chars().count() > 220 {
                format!(
                    "{}...",
                    summary.chars().take(217).collect::<String>().trim_end()
                )
            } else {
                summary.to_string()
            };
            m["title"] = json!(lead);
            m["summary"] = json!(format!("Official record: {title}"));
        }
        self.matters.push(m)
    }
}
struct Person {
    id: i32,
    name: String,
    parts: Name,
    state: String,
    representative: bool,
    note: String,
}
fn select<'a>(people: &[&'a Person], want: &Name, state: Option<&str>) -> Vec<&'a Person> {
    let mut candidates = people
        .iter()
        .copied()
        .filter(|p| same(want, &p.parts))
        .collect::<Vec<_>>();
    if candidates.len() > 1
        && let Some(s) = state
    {
        let query = ALIASES["STATES"][s].as_str().unwrap_or(s);
        let narrowed = candidates
            .iter()
            .copied()
            .filter(|p| p.state.contains(query))
            .collect::<Vec<_>>();
        if !narrowed.is_empty() {
            candidates = narrowed
        }
    }
    if candidates.len() > 1 {
        let exact = candidates
            .iter()
            .copied()
            .filter(|p| p.parts.full == want.full)
            .collect::<Vec<_>>();
        if exact.len() == 1 {
            return exact;
        }
    }
    candidates
}
// Keep the original individual search when an earlier sweep already wrapped it.
fn prior_note(note: &str) -> Option<&str> {
    if note.starts_with("Official-list sweep") {
        note.split_once(" Earlier search. ")
            .or_else(|| note.split_once(" Earlier search: "))
            .map(|(_, tail)| tail)
    } else {
        (!note.trim().is_empty()).then_some(note)
    }
}

pub(super) async fn run(db: &Client, args: &[String]) -> Result<()> {
    let (flags, paths) = files(args, &["date", "out"])?;
    let date = flags
        .get("date")
        .map(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d"))
        .transpose()?
        .unwrap_or_else(|| Utc::now().date_naive());
    let people=db.query(r#"SELECT p.id,p.name::text,coalesce(p.jurisdiction,'')||' '||coalesce(p.office,''),p.role='representative',coalesce(n.note,'') FROM "Person" p LEFT JOIN "PersonResearchNote" n ON n."personId"=p.id AND n.topic='legal' ORDER BY p.id"#,&[]).await?.iter().map(|r|{
 let name:String=r.get(1);
 Person{id:r.get(0),parts:parts(&name),name,state:r.get(2),representative:r.get(3),note:r.get(4)}
 }).collect::<Vec<_>>();
    let mut by_last = BTreeMap::<&str, Vec<&Person>>::new();
    for person in &people {
        by_last.entry(&person.parts.last).or_default().push(person);
    }
    let mut entries = 0;
    let mut found = BTreeMap::<i32, Found>::new();
    let mut unmatched = BTreeMap::<String, usize>::new();
    let mut ambiguous = vec![];
    let mut lists = BTreeSet::new();
    for path in paths {
        let list = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("Invalid file name")?;
        lists.insert(list.to_owned());
        let data: Vec<Value> = serde_json::from_reader(fs::File::open(&path)?)?;
        for v in data {
            let name = v["name"].as_str().ok_or("Missing sweep name")?;
            entries += 1;
            let want = parts(name);
            let candidates = select(
                by_last
                    .get(want.last.as_str())
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
                &want,
                v["state"].as_str(),
            );
            match candidates.as_slice(){
 []=>*unmatched.entry(name.to_string()).or_default()+=1,
 [person]=>found.entry(person.id).or_default().record(list,v["matter"].clone()),
 _=>ambiguous.push(json!({"name":name,"state":v["state"],"candidates":candidates.iter().map(|p|format!("{} {}",p.id,p.name)).collect::<Vec<_>>()}))
 }
        }
    }
    let mut matters = vec![];
    let mut notes = vec![];
    let mut matched = vec![];
    let scope = lists.into_iter().collect::<Vec<_>>().join(", ");
    for p in &people {
        let id = p.id;
        let mut note = format!("Official-list sweep {date} using the supplied files ({scope}). ");
        if let Some(entry) = found.get(&id) {
            let n = entry.matters.len();
            let open = entry.open;
            matched
                .push(json!({"id":id,"name":p.name,"lists":entry.lists,"resolved":n,"open":open}));
            let sources = entry.lists.join(", ");
            note.push_str(&format!(
                "Named in {sources}. {n} matters retained and {open} open reviews or notices excluded. "
            ));
            if n > 0 {
                matters.push(json!({"id":id,"name":p.name,"mattersChecked":true,"matters":entry.matters,"note":note}))
            }
        } else if p.representative {
            note.push_str("No match in these files. ")
        } else {
            continue;
        }
        note.push_str("This review covers only the supplied lists. It does not establish the absence of other court, election enforcement, state ethics or bar records.");
        if let Some(previous) = prior_note(&p.note) {
            note.push_str(&format!(" Earlier search. {previous}"))
        }
        notes.push(json!({"id":id,"name":p.name,"note":note.chars().take(3900).collect::<String>(),"coverage":"partial"}));
    }
    let absent = unmatched
        .into_iter()
        .map(|(name, n)| json!({"name":name,"n":n}))
        .collect::<Vec<_>>();
    if !flags.contains_key("dry-run") {
        let dir = Path::new(flags.get("out").ok_or("Use --out DIRECTORY")?);
        fs::create_dir_all(dir)?;
        let files = [
            ("matters", &matters),
            ("people", &matched),
            ("notes", &notes),
            ("unmatched", &absent),
            ("ambiguous", &ambiguous),
        ]
        .map(|(kind, items)| (dir.join(format!("sweep-{kind}.json")), items));
        if files.iter().any(|(p, _)| p.exists()) {
            return Err("Output files exist, select a fresh directory".into());
        }
        for (p, rows) in files {
            serde_json::to_writer_pretty(fs::File::create_new(p)?, rows)?
        }
    }
    println!(
        "{} notes, {entries} entries, {} people matched, {} with matters, {} unmatched names, {} ambiguous",
        notes.len(),
        matched.len(),
        matters.len(),
        absent.len(),
        ambiguous.len()
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matching() {
        assert!(same(&parts("Bill J. García Jr."), &parts("William Garcia")));
        assert!(same(&parts("A. Smith"), &parts("Andy Smith")));
        assert!(same(&parts("Mary “Pat” Jones"), &parts("Patrick Jones")));
        assert!(!same(&parts("Jo Smith"), &parts("John Smith")));
    }
    #[test]
    fn retains_individual_research() {
        assert_eq!(
            prior_note("Official-list sweep old. Earlier search: Prior finding"),
            Some("Prior finding")
        );
        assert_eq!(
            prior_note("Official-list sweep old. Earlier search. Prior finding"),
            Some("Prior finding")
        );
        assert_eq!(prior_note("Official-list sweep old."), None);
    }
    #[test]
    fn outcomes() {
        let mut f = Found::default();
        let record = json!({"status":"charged","title":"Statement of the office","summary":"Agency filed charges","sourceUrl":"https://example.org"});
        for list in ["ethics", "doj", "doj"] {
            f.record(list, record.clone())
        }
        assert_eq!(f.open, 1);
        assert_eq!(f.matters.len(), 1);
        assert_eq!(f.matters[0]["title"], "Agency filed charges");
    }
}

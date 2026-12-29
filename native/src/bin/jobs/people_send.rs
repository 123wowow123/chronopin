use super::*;
use crate::remote_admin::{self, Admin};
fn selectors(raw: Option<&str>) -> Result<Vec<String>> {
    let mut slugs = BTreeSet::new();
    if let Some(value) = raw {
        for part in value.split(',') {
            let slug = part.trim();
            if slug.is_empty()
                || slug.len() > 512
                || !slug.chars().all(|c| c.is_alphanumeric() || c == '-')
            {
                return Err("Expected --only slug,slug".into());
            }
            slugs.insert(slug.to_string());
        }
    }
    Ok(slugs.into_iter().collect())
}
pub(super) async fn run(db: &mut Client, args: &[String]) -> Result<()> {
    let f = parse(args, &["prod", "dry-run"], &["only", "base", "token-file"])?;
    let slugs = selectors(f.get("only").map(String::as_str))?;
    let base = f.get("base").ok_or("Supply --base with the API origin")?;
    remote_admin::origin(base)?;
    let target = if f.contains_key("dry-run") {
        None
    } else {
        Some(Admin::new(
            base,
            f.get("token-file").map(fs::read_to_string).transpose()?,
        )?)
    };
    let tx = db
        .build_transaction()
        .isolation_level(tokio_postgres::IsolationLevel::RepeatableRead)
        .read_only(true)
        .start()
        .await?;
    let rows=tx.query(r#"SELECT id,slug::text,jsonb_build_object('govtrackId',"govtrackId",'wikidataId',"wikidataId") FROM "Person"
        WHERE cardinality($1::text[])=0 OR slug::text=ANY($1) ORDER BY id"#,&[&slugs]).await?;
    if !slugs.is_empty() && slugs.len() != rows.len() {
        return Err("Unknown or ambiguous slug in --only".into());
    }
    let mut payloads = Vec::with_capacity(rows.len());
    for row in rows {
        let id: i32 = row.get(0);
        let slug: String = row.get(1);
        let ids: Value = row.get(2);
        let mut body: Value = tx
            .query_one(include_str!("person_profile.sql"), &[&id])
            .await?
            .get(0);
        let o = body.as_object_mut().ok_or("Expected a profile")?;
        o.remove("id");
        o.extend(ids.as_object().ok_or("Missing identifier object")?.clone());
        shared::apply(None, &tx, &body, true)
            .await
            .map_err(|e| format!("{slug} cannot be submitted: {e}"))?;
        payloads.push((slug, body));
    }
    tx.commit().await?;
    for (slug, body) in &payloads {
        if let Some(admin) = &target {
            admin
                .call("POST", "/api/people", Some(body))
                .await
                .map_err(|e| format!("{slug} failed: {e}"))?;
            println!("sent {slug}")
        } else {
            println!("would send {slug}")
        }
    }
    println!(
        "{} profiles {}",
        payloads.len(),
        if target.is_some() { "sent" } else { "checked" }
    );
    Ok(())
}
#[test]
fn explicit_selection_never_broadens() {
    assert!(selectors(Some("")).is_err());
    assert!(selectors(Some("a, ")).is_err());
    assert!(selectors(Some("foo/bar")).is_err());
    assert_eq!(selectors(Some("aaa, b-c,aaa")).unwrap(), ["aaa", "b-c"]);
    assert!(selectors(None).unwrap().is_empty());
}

pub(super) struct Directory {
    pub people: BTreeMap<i32, Value>,
    pub admin: Option<Admin>,
}
impl Directory {
    pub async fn load(f: &Flags, write: bool) -> Result<Option<Self>> {
        if !f.contains_key("prod") {
            if ["base", "token-file", "people-file"]
                .iter()
                .any(|k| f.contains_key(*k))
            {
                return Err("Remote options require --prod".into());
            }
            return Ok(None);
        }
        let (list, admin) = if let Some(file) = f.get("people-file") {
            if write {
                return Err("The cached remote directory is for preview only".into());
            }
            (serde_json::from_reader(fs::File::open(file)?)?, None)
        } else {
            let base = f.get("base").ok_or("Supply --base with the API origin")?;
            let admin = Admin::new(
                base,
                f.get("token-file").map(fs::read_to_string).transpose()?,
            )?;
            (admin.call("GET", "/api/people", None).await?, Some(admin))
        };
        Self::from_list(list, admin).map(Some)
    }
    fn from_list(list: Value, admin: Option<Admin>) -> Result<Self> {
        let mut people = BTreeMap::new();
        for person in list.as_array().ok_or("Expected remote person array")? {
            let id = person["id"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .filter(|id| *id > 0)
                .ok_or("Invalid person ID")?;
            if person["name"].as_str().is_none_or(|s| s.trim().is_empty())
                || people.insert(id, person.clone()).is_some()
            {
                return Err("Unsupported or duplicate remote identity".into());
            }
        }
        if people.is_empty() {
            return Err("Refusing empty remote directory".into());
        }
        Ok(Self { people, admin })
    }
    pub fn exact(&self, name: &str) -> Result<i32> {
        let mut matches = self.people.iter().filter(|(_, p)| p["name"] == name);
        let (id, _) = matches.next().ok_or("Missing remote person")?;
        if matches.next().is_some() {
            return Err("Ambiguous remote name".into());
        }
        Ok(*id)
    }
}
#[test]
fn unique_profiles_only() {
    assert!(Directory::from_list(json!([]), None).is_err());
    assert!(
        Directory::from_list(json!([{"id":1,"name":"One"},{"id":1,"name":"Two"}]), None).is_err()
    );
    let directory = Directory::from_list(
        json!([{"id":1,"name":"One"},{"id":2,"name":"One"},{"id":3,"name":"Two"}]),
        None,
    )
    .unwrap();
    assert!(directory.exact("One").is_err());
    assert!(directory.exact("Missing").is_err());
    assert_eq!(directory.exact("Two").unwrap(), 3);
}

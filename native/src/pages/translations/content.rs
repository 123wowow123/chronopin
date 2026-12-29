use super::*;
#[derive(Deserialize)]
struct Field {
    name: String,
    kind: String,
    max: Option<usize>,
}
#[derive(Deserialize)]
pub(super) struct Def {
    pub(super) name: String,
    source: String,
    keys: Vec<String>,
    target: Vec<String>,
    fields: Vec<Field>,
    live: String,
    pin: bool,
    pub(super) note: String,
}
pub(super) static TABLES: LazyLock<Vec<Def>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("tables.json")).expect("translation registry")
});
pub(super) fn find(name: &str) -> Result<&'static Def> {
    TABLES.iter().find(|d| d.name == name).ok_or(BAD)
}
fn same_shape(en: &Value, translated: &Value) -> bool {
    match (en, translated) {
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, v)| b.get(key).is_some_and(|w| same_shape(v, w)))
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(v, w)| same_shape(v, w))
        }
        (Value::String(_), Value::String(_)) => true,
        _ => en == translated,
    }
}
// JSON.stringify writes integral numbers without a fractional suffix. Object
// keys are sorted for the source digest, even if a Cargo feature preserves order.
fn canonical(v: &Value) -> String {
    match v {
        Value::Array(a) => format!(
            "[{}]",
            a.iter().map(canonical).collect::<Vec<_>>().join(",")
        ),
        Value::Object(o) => {
            let mut keys = o.keys().collect::<Vec<_>>();
            keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            format!(
                "{{{}}}",
                keys.iter()
                    .map(|k| format!("{}:{}", json!(k), canonical(&o[*k])))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
        Value::Number(n) => n
            .as_f64()
            .map(|x| {
                if x == 0. {
                    "0".to_owned()
                } else if !(1e-6..1e21).contains(&x.abs()) {
                    let (mantissa, exp) = format!("{x:e}")
                        .split_once('e')
                        .map(|(s, e)| (s.to_owned(), e.parse::<i32>().unwrap()))
                        .unwrap();
                    format!("{mantissa}e{exp:+}")
                } else {
                    x.to_string()
                }
            })
            .unwrap_or_else(|| n.to_string()),
        _ => v.to_string(),
    }
}
fn names(keys: &[String]) -> String {
    keys.iter()
        .map(|k| format!(r#""{k}""#))
        .collect::<Vec<_>>()
        .join(",")
}
fn object<'a>(keys: impl Iterator<Item = &'a str>) -> String {
    format!(
        "jsonb_build_object({})",
        keys.map(|k| format!(r#"'{k}',s."{k}""#))
            .collect::<Vec<_>>()
            .join(",")
    )
}
impl Def {
    fn hash(&self, v: &Value) -> String {
        pin::hash(&format!(
            "[{}]",
            self.fields
                .iter()
                .map(|f| canonical(&v[&f.name]))
                .collect::<Vec<_>>()
                .join(",")
        ))
    }
    fn select(&self) -> String {
        object(self.fields.iter().map(|f| f.name.as_str()))
    }
    pub(super) async fn due(
        &self,
        tx: &Transaction<'_>,
        langs: &[&str],
        limit: i64,
        after: i64,
    ) -> Result<(i64, Vec<Value>)> {
        let source = &self.source;
        let keys = object(self.keys.iter().map(String::as_str));
        let fields = self.select();
        let matches = self
            .keys
            .iter()
            .zip(&self.target)
            .map(|(key, target)| format!(r#"s."{key}"=t."{target}""#))
            .collect::<Vec<_>>()
            .join(" AND ");
        let join = if self.pin {
            r#"JOIN "Pin" p ON p.id=s."pinId" AND p."utcDeletedDateTime" IS NULL"#
        } else {
            ""
        };
        let order = self
            .keys
            .iter()
            .map(|k| format!(r#"s."{k}""#))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            r#"SELECT {keys},{fields},(SELECT jsonb_object_agg(t.locale,trim(t."sourceHash")) FROM "{source}Translation" t WHERE {matches})
 FROM "{source}" s {join} WHERE {} ORDER BY {order} LIMIT $1 OFFSET $2"#,
            self.live
        );
        let rows = tx.query(&sql, &[&limit, &after]).await.map_err(db_error)?;
        let len = rows.len() as i64;
        let mut due = vec![];
        for row in rows {
            let key: Value = row.get(0);
            let fields: Value = row.get(1);
            let have = row.get::<_, Option<Value>>(2).unwrap_or_default();
            let hash = self.hash(&fields);
            let missing = langs
                .iter()
                .copied()
                .filter(|&lang| have[lang] != hash)
                .collect::<Vec<_>>();
            if !missing.is_empty() {
                due.push(json!({"key":key,"fields":fields,"sourceHash":hash,"locales":missing}))
            }
        }
        Ok((len, due))
    }
    pub(super) async fn save(
        &self,
        tx: &Transaction<'_>,
        row: &Value,
        locale: &str,
    ) -> Result<Option<String>> {
        let mut key = json!({});
        for name in &self.keys {
            let value = &row["key"][name];
            let valid = if name == "day" {
                value
                    .as_str()
                    .is_some_and(|s| s.parse::<NaiveDate>().is_ok())
            } else if matches!(name.as_str(), "sign" | "transits") {
                value.as_str().is_some_and(|s| !s.is_empty())
            } else {
                record_id(value).is_some()
            };
            if !valid {
                return Ok(Some("key incomplete".into()));
            }
            key[name] = value.clone();
        }
        let source = &self.source;
        let matches = self
            .keys
            .iter()
            .map(|k| format!(r#"s."{k}"=k."{k}""#))
            .collect::<Vec<_>>()
            .join(" AND ");
        let sql = format!(
            r#"SELECT {} FROM "{source}" s JOIN jsonb_populate_record(NULL::"{source}",$1) k ON {matches} FOR SHARE OF s"#,
            self.select()
        );
        let Some(src) = tx.query_opt(&sql, &[&key]).await.map_err(db_error)? else {
            return Ok(Some("no such source row".into()));
        };
        let en: Value = src.get(0);
        let hash = self.hash(&en);
        if row["sourceHash"] != hash {
            return Ok(Some("the source changed since".into()));
        }
        let mut data = json!({"sourceHash":hash,"locale":locale});
        for (k, t) in self.keys.iter().zip(&self.target) {
            data[t] = key[k].clone()
        }
        for f in &self.fields {
            let name = &f.name;
            let text = &row["fields"][name];
            if en[name].is_null() {
                data[name] = Value::Null
            } else if f.kind == "text" {
                let s = text.as_str().unwrap_or_default().trim();
                if !s.chars().any(char::is_alphanumeric) {
                    return Ok(Some(format!("{name} empty")));
                }
                if f.max.is_some_and(|n| s.encode_utf16().count() > n) {
                    return Ok(Some(format!("{name} too long")));
                }
                data[name] = s.into();
            } else if same_shape(&en[name], text) {
                data[name] = text.clone()
            } else {
                return Ok(Some(format!("{name} changed shape")));
            }
        }
        let keys = format!("{},locale", names(&self.target));
        let fields = self
            .fields
            .iter()
            .map(|f| f.name.clone())
            .chain(std::iter::once("sourceHash".to_owned()))
            .collect::<Vec<_>>();
        let updates = fields
            .iter()
            .map(|k| format!(r#""{k}"=excluded."{k}""#))
            .collect::<Vec<_>>()
            .join(",");
        let cols = format!("{keys},{}", names(&fields));
        let sql = format!(
            r#"INSERT INTO "{source}Translation"({cols}) SELECT {cols} FROM jsonb_populate_record(NULL::"{source}Translation",$1)
 ON CONFLICT({keys}) DO UPDATE SET {updates},"utcUpdatedDateTime"=now()"#
        );
        tx.execute(&sql, &[&data]).await.map_err(db_error)?;
        Ok(None)
    }
}
pub(super) async fn coverage(tx: &Transaction<'_>, locales: &[&str]) -> Result<Value> {
    let mut tables = vec![];
    for d in TABLES.iter() {
        let mut sources = 0;
        let mut due = 0;
        loop {
            let (len, rows) = d.due(tx, locales, 250, sources).await?;
            sources += len;
            due += rows.len() as i64;
            if len < 250 {
                break;
            }
        }
        let fields = d
            .fields
            .iter()
            .map(|f| json!({"name":f.name,"kind":f.kind}))
            .collect::<Vec<_>>();
        tables.push(json!({"name":d.name,"source":d.source,"translation":format!("{}Translation",d.source),"fields":fields,"note":d.note,"sources":sources,"complete":sources-due,"due":due}));
    }
    Ok(json!({"locales":locales,"tables":tables}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn structural_integrity() {
        let a = json!({"a":[1,"two",false]});
        assert!(same_shape(&a, &json!({"a":[1,"deux",false]})));
        assert!(!same_shape(&a, &json!({"a":[2,"deux",false]})));
        assert!(!same_shape(&a, &json!({"b":[1,"deux",false]})));
        assert_eq!(
            canonical(&json!({"z":10.0,"a":1e-7})),
            r#"{"a":1e-7,"z":10}"#
        );
        assert_eq!(TABLES.len(), 15);
        assert!(find("company-wiki").is_ok());
        assert!(find("CompanyWiki").is_err());
    }
}

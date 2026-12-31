//! Profile renames from migration 0224 also apply to late imports and old alerts.
use serde_json::{Value, json};
use std::sync::LazyLock;

const RENAMED: &[(&str, &str, &str)] = &[
    ("shrubstack", "le-shrub", "Le Shrub"),
    ("hfir", "hfi-research", "HFI Research"),
];

pub(crate) fn canonical(slug: &str) -> &str {
    RENAMED.iter().find(|r| r.0 == slug).map_or(slug, |r| r.1)
}

pub(crate) fn identity<'a>(slug: &'a str, name: &'a str) -> (&'a str, &'a str) {
    RENAMED
        .iter()
        .find(|r| r.0 == slug || r.1 == slug)
        .map_or((slug, name), |r| (r.1, r.2))
}

pub(crate) fn profile_slugs(slug: &str) -> Vec<&str> {
    std::iter::once(slug)
        .chain(RENAMED.iter().filter(|r| r.1 == slug).map(|r| r.0))
        .collect()
}

// Bind as $1 in MOVES. Use the same identity map for SQL, routing and writes.
pub(crate) static ALIASES: LazyLock<Value> = LazyLock::new(|| {
    Value::Array(
        RENAMED
            .iter()
            .map(|(legacy, slug, name)| json!({"legacy":legacy,"slug":slug,"name":name}))
            .collect(),
    )
});

// Follow the table's unique key. Prefer the canonical record when both
// spellings imported the same move. Count and limit only after deduplication.
pub(crate) const MOVES: &str = r#"
WITH aliases AS (
  SELECT * FROM jsonb_to_recordset($1::jsonb) AS a(legacy text, slug text, name text)
), moves AS (
  SELECT t.*, coalesce(a.slug,t."traderSlug") AS slug, coalesce(a.name,t."traderName") AS name
  FROM "TraderPosition" t LEFT JOIN aliases a ON a.legacy=t."traderSlug"
  WHERE a.slug IS NULL OR NOT EXISTS (
    SELECT FROM "TraderPosition" c
    WHERE c."traderSlug"=a.slug AND c.ticker=t.ticker AND c.instrument=t.instrument
      AND c.action=t.action AND c."tradeDate"=t."tradeDate"
  )
)
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_links_and_new_imports_share_the_profile_identity() {
        for &(legacy, slug, name) in RENAMED {
            assert_eq!(canonical(legacy), slug);
            assert_eq!(canonical(slug), slug);
            assert_eq!(profile_slugs(slug), [slug, legacy]);
            assert_eq!(identity(legacy, "Legacy name"), (slug, name));
            assert_eq!(identity(slug, name), (slug, name));
        }
        assert_eq!(identity("other", "Other"), ("other", "Other"));
        assert_eq!(canonical("shrubstack-other"), "shrubstack-other");
        assert_eq!(profile_slugs("other"), ["other"]);
    }
}

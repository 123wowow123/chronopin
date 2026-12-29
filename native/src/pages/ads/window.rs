// Both inventory and replenishment read the same leap-year and lunar calendar.
use chrono::{Duration, NaiveDate};
use serde_json::Value;
use std::collections::BTreeMap;

pub(super) fn active(
    calendar: &Value,
    today: NaiveDate,
    before: i64,
    after: i64,
) -> BTreeMap<String, i64> {
    let mut found = BTreeMap::new();
    for offset in -before..=after {
        let Some(day) = today.checked_sub_signed(Duration::days(offset)) else {
            continue;
        };
        let rows = &calendar["days"][day.format("%Y").to_string()][day.format("%m-%d").to_string()];
        for pair in rows.as_array().into_iter().flatten() {
            if let (Some(id), Some(n)) = (pair[0].as_str(), pair[1].as_i64()) {
                let since = offset + n - 1;
                if since >= -before {
                    found.insert(id.to_owned(), since);
                }
            }
        }
    }
    found
}
#[test]
fn rolling_window() {
    let data = serde_json::json!({"days":{"2026":{"01-01":[["ny",1]],"01-02":[["ny",2]]}}});
    for (day, offset) in [
        ("2025-11-16", None),
        ("2025-11-17", Some(-45)),
        ("2026-01-09", Some(8)),
        ("2026-01-10", None),
    ] {
        assert_eq!(
            active(&data, day.parse().unwrap(), 45, 7)
                .get("ny")
                .copied(),
            offset
        );
    }
}

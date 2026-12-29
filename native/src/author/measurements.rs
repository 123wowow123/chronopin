use super::rubrics::{field, url};
use super::*;
pub(super) const SPECS: &[super::rubrics::Spec] = &[
    ("project", "PinProject", ""),
    ("dam", "PinDam", ""),
    ("energy", "PinEnergy", ""),
    ("power", "PinPower", ""),
    ("datacenter", "PinDatacenter", ""),
    ("model-training", "PinModelTraining", ""),
    ("purpose", "PinPurpose", ""),
];
fn choice(value: &V, allowed: &str, default: V) -> Result<V> {
    if value.is_null() || value == "" {
        return Ok(default);
    }
    if allowed.split_whitespace().any(|k| value == k) {
        Ok(value.clone())
    } else {
        Err(BAD)
    }
}
pub(super) fn validate(kind: &str, b: &V) -> Result<V> {
    let mut v = json!({"sourceUrl":url(&b["sourceUrl"])?});
    if kind == "purpose" {
        for (key, max) in [("problem", 600), ("solution", 600), ("beneficiaries", 300)] {
            v[key] = field(&b[key], max)?
        }
        return if v["problem"].is_null() {
            Err(BAD)
        } else {
            Ok(v)
        };
    }
    v["note"] = field(&b["note"], 500)?;
    let numbers: &[(&str, f64, bool)] = match kind {
        "power" => &[("megawatts", 1e7, false)],
        "energy" => &[("gwh", 1e8, false)],
        "project" => &[
            ("units", 1e7, true),
            ("affordableUnits", 1e7, true),
            ("rooms", 1e6, true),
            ("seats", 1e7, true),
            ("beds", 1e6, true),
            ("stories", 1000., true),
            ("sqft", 1e12, true),
            ("acres", 1e9, false),
            ("parking", 1e7, true),
            ("parkAcres", 1e9, false),
        ],
        "datacenter" => &[
            ("waterGallonsPerDay", 1e12, false),
            ("chips", 1e12, true),
            ("h100Equivalents", 1e12, false),
            ("acres", 1e9, false),
            ("sqft", 1e12, true),
            ("buildings", 1e6, true),
            ("generators", 1e6, true),
        ],
        "dam" => &[
            ("heightFt", 5000., false),
            ("crestLengthFt", 1e6, false),
            ("storageAcreFt", 1e10, true),
            ("addedStorageAcreFt", 1e10, true),
            ("capacityMw", 1e6, false),
        ],
        "model-training" => &[
            ("parametersBillions", f64::MAX, false),
            ("trainingComputeFlop", f64::MAX, false),
            ("trainingDays", f64::MAX, false),
            ("datasetSize", f64::MAX, false),
            ("hardwarePinId", 2147483648., true),
        ],
        _ => return Err(BAD),
    };
    let mut any = false;
    for &(k, max, integer) in numbers {
        let raw = &b[k];
        if raw.is_null() || raw == "" {
            v[k] = V::Null;
            continue;
        }
        let n = raw
            .as_f64()
            .or_else(|| raw.as_str()?.parse().ok())
            .filter(|x| *x > 0. && *x < max)
            .ok_or(BAD)?;
        v[k] = if integer {
            json!(n.round() as i64)
        } else {
            json!(n)
        };
        any = true;
    }
    match kind {
        "energy" => {
            v["basis"] = choice(
                &b["basis"],
                "published contracted calculated",
                json!("published"),
            )?
        }
        "power" => {
            v["kind"] = choice(&b["kind"], "generation usage storage", V::Null)?;
            if v["kind"].is_null() {
                return Err(BAD);
            }
            v["source"] = json!("hand")
        }
        "project" | "dam" => {
            v["basis"] = choice(&b["basis"], "published planned reported", V::Null)?;
            if kind == "project" {
                v["source"] = json!("hand");
                if let (Some(a), Some(u)) = (v["affordableUnits"].as_i64(), v["units"].as_i64()) {
                    if a > u {
                        return Err(BAD);
                    }
                }
            } else {
                v["damType"] = choice(
                    &b["damType"],
                    "embankment concrete rcc rockfill earthfill gravity arch other",
                    V::Null,
                )?;
                v["scope"] = choice(&b["scope"], "new raise safety outlet storage", V::Null)?;
                v["river"] = field(&b["river"], 120)?;
                v["owner"] = field(&b["owner"], 160)?;
                v["state"] = field(&b["state"], 2)?;
                if let Some(s) = v["state"].as_str() {
                    if s.len() != 2 || !s.bytes().all(|c| c.is_ascii_alphabetic()) {
                        return Err(BAD);
                    }
                    v["state"] = json!(s.to_ascii_uppercase())
                }
                any |= !v["scope"].is_null() || !v["damType"].is_null();
            }
        }
        "datacenter" => {
            v["waterBasis"] = choice(
                &b["waterBasis"],
                "published permitted estimated",
                if v["waterGallonsPerDay"].is_null() {
                    V::Null
                } else {
                    json!("published")
                },
            )?;
            for (k, max) in [("chipModel", 120), ("cooling", 120), ("powerSource", 200)] {
                v[k] = field(&b[k], max)?;
                any |= !v[k].is_null()
            }
        }
        "model-training" => {
            v["basis"] = choice(&b["basis"], "published estimated", V::Null)?;
            v["trainingHardware"] = field(&b["trainingHardware"], 200)?;
            v["datasetUnit"] = field(&b["datasetUnit"], 24)?;
            if !v["datasetSize"].is_null() && v["datasetUnit"].is_null() {
                return Err(BAD);
            }
            any |= !v["trainingHardware"].is_null();
        }
        _ => return Err(BAD),
    }
    if !any {
        return Err(BAD);
    }
    Ok(v)
}
#[test]
fn invalid_quantities() {
    for (kind, b) in [
        ("energy", json!({"gwh":0})),
        ("dam", json!({"state":"X","heightFt":300})),
        ("project", json!({"units":10,"affordableUnits":20})),
        ("power", json!({"megawatts":100})),
        ("model-training", json!({"datasetSize":1})),
    ] {
        assert_eq!(validate(kind, &b), Err(BAD))
    }
}

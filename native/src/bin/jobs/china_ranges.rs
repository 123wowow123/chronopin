//! APNIC delegated-file converter. IPv6 keys are the upper 64 bits.
use super::*;
use std::{
    io::Write,
    net::{Ipv4Addr, Ipv6Addr},
};
fn merge(mut src: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    src.sort_unstable();
    let mut merged: Vec<(u64, u64)> = Vec::new();
    for (start, end) in src {
        if let Some(last) = merged.last_mut()
            && start <= last.1.saturating_add(1)
        {
            last.1 = last.1.max(end)
        } else {
            merged.push((start, end))
        }
    }
    merged
}
fn convert(text: &str) -> Result<Value> {
    let mut v4 = vec![];
    let mut v6 = vec![];
    for line in text.lines().filter(|s| s.starts_with("apnic|CN|")) {
        let parts = line.split('|').collect::<Vec<_>>();
        if parts.len() < 5 {
            return Err("Malformed APNIC record".into());
        }
        match parts[2] {
            "ipv4" => {
                let start = u32::from(parts[3].parse::<Ipv4Addr>()?);
                let count = parts[4].parse::<u64>()?;
                let end = (start as u64)
                    .checked_add(count.checked_sub(1).ok_or("Empty IPv4 range")?)
                    .ok_or("IPv4 overflow")?;
                if end > u32::MAX as u64 {
                    return Err("IPv4 overflow".into());
                }
                v4.push((start as u64, end))
            }
            "ipv6" => {
                let ip = u128::from(parts[3].parse::<Ipv6Addr>()?);
                let bits = parts[4].parse::<u32>()?;
                if !(1..=64).contains(&bits) {
                    return Err("Only /1 to /64 APNIC IPv6 allocations are supported".into());
                }
                let mask = u128::MAX >> bits;
                if ip & mask != 0 {
                    return Err("Unaligned IPv6 allocation".into());
                }
                v6.push(((ip >> 64) as u64, ((ip | mask) >> 64) as u64))
            }
            _ => {}
        }
    }
    if v4.is_empty() || v6.is_empty() {
        return Err("Missing mainland IPv4 or IPv6 allocations".into());
    }
    Ok(json!({"v4":merge(v4),"v6":merge(v6)}))
}
pub(super) fn run(args: &[String]) -> Result<()> {
    let flags = parse(args, &[], &["file", "out"])?;
    let data = convert(&fs::read_to_string(
        flags
            .get("file")
            .ok_or("Pass --file delegated-apnic-latest")?,
    )?)?;
    let mut out = fs::File::create_new(flags.get("out").ok_or("Pass --out FILE")?)?;
    writeln!(out, "{data}")?;
    println!(
        "{} IPv4 ranges, {} IPv6 ranges",
        data["v4"].as_array().unwrap().len(),
        data["v6"].as_array().unwrap().len()
    );
    Ok(())
}
#[test]
fn delegated() {
    let src = "apnic|JP|ipv4|1.1.1.1|1\napnic|CN|ipv4|1.0.0.4|4\napnic|CN|ipv4|1.0.0.0|4\napnic|CN|ipv4|1.0.0.1|3\napnic|CN|ipv6|2400:3200::|32\napnic|CN|ipv6|ffff:ffff:ffff:ffff::|64";
    let got = convert(src).unwrap();
    assert_eq!(got["v4"], json!([[16777216, 16777223]]));
    assert_eq!(
        got["v6"],
        json!([
            [0x2400320000000000u64, 0x24003200ffffffffu64],
            [u64::MAX, u64::MAX]
        ])
    );
    for row in [
        "ipv6|::|65",
        "ipv6|2400:3200::1|32",
        "ipv4|1.0.0.1|0",
        "ipv4|255.255.255.255|2",
    ] {
        assert!(convert(&format!("{src}\napnic|CN|{row}")).is_err())
    }
}

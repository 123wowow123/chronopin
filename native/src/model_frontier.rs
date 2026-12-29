fn num(v: &V) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.trim().parse().ok())
        .filter(|n| n.is_finite())
}
fn frontier(entries: &mut [V]) {
    let mut order = (0..entries.len()).collect::<Vec<_>>();
    let price = |i: usize| num(&entries[i]["price"]).unwrap_or(f64::INFINITY);
    order.sort_by(|&a, &b| {
        price(a)
            .total_cmp(&price(b))
            .then_with(|| entries[b]["elo"].as_i64().cmp(&entries[a]["elo"].as_i64()))
    });
    let mut best = HashMap::new();
    for i in order {
        let p = &mut entries[i];
        let top = best.entry(p["year"].as_i64()).or_insert(i64::MIN);
        let score = p["elo"].as_i64().unwrap_or_default();
        p["frontier"] = (score > *top).into();
        *top = (*top).max(score)
    }
}

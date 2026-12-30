use super::*;
use chrono::Datelike;

#[derive(Clone, Copy)]
struct Point<'a> {
    row: &'a Value,
    at: i64,
    score: f64,
}
fn points<'a>(data: &'a Value, key: &str) -> Vec<Point<'a>> {
    // Both arrays arrive in ascending time order.
    items(data, key)
        .iter()
        .filter_map(|row| {
            let at = row["at"].as_i64()?;
            let score = row["score"].as_f64()?;
            DateTime::from_timestamp(at, 0)?;
            (-1.0..=1.0)
                .contains(&score)
                .then_some(Point { row, at, score })
        })
        .collect()
}

fn mean(points: &[Point]) -> f64 {
    points.iter().map(|p| p.score).sum::<f64>() / points.len().max(1) as f64
}

fn shift(points: &[Point]) -> Option<(usize, f64)> {
    if points.len() < 4 {
        return None;
    }
    let split = points.len() - ((points.len() + 1) / 3).max(2);
    Some((split, mean(&points[split..]) - mean(&points[..split])))
}

// Use UTC calendar periods for the line. The dots keep their actual dates.
fn buckets(series: &[Point], yearly: bool) -> Vec<(i64, f64)> {
    let mut groups = BTreeMap::new();
    for p in series {
        let Some(dt) = DateTime::from_timestamp(p.at, 0) else {
            continue;
        };
        let month = if yearly { 1 } else { dt.month() };
        let Some(first) = NaiveDate::from_ymd_opt(dt.year(), month, 1) else {
            continue;
        };
        let Some(next) = first.checked_add_months(Months::new(if yearly { 12 } else { 1 })) else {
            continue;
        };
        let at = (first.and_time(chrono::NaiveTime::MIN).and_utc().timestamp()
            + next.and_time(chrono::NaiveTime::MIN).and_utc().timestamp())
            / 2;
        let (sum, count) = groups.entry(at).or_insert((0.0, 0));
        *sum += p.score;
        *count += 1;
    }
    groups
        .into_iter()
        .map(|(at, (sum, n))| (at, sum / n as f64))
        .collect()
}

#[derive(Default)]
pub(super) struct Scores<'a> {
    pins: Vec<Point<'a>>,
    comments: Vec<Point<'a>>,
}

impl<'a> Scores<'a> {
    pub(super) fn new(data: &'a Value) -> Self {
        Self {
            pins: points(data, "pins"),
            comments: points(data, "comments"),
        }
    }
    fn explanation(&self, html: &mut String, now: i64) {
        let (past, future) = self
            .pins
            .split_at(self.pins.partition_point(|p| p.at <= now));
        let average = mean(&self.pins);
        if !self.pins.is_empty() {
            let _ = write!(
                html,
                "News average {average:+.2} across {} scored pins. ",
                self.pins.len()
            );
        }
        let mut recent = if past.is_empty() { future } else { past };
        if let Some((split, delta)) = shift(past) {
            recent = &past[split..];
            let direction = if delta >= 0.15 {
                "up"
            } else if delta <= -0.15 {
                "down"
            } else {
                "steady"
            };
            let _ = write!(
                html,
                "Recent news is {direction} ({:+.2}, previously {:+.2}). ",
                mean(recent),
                mean(&past[..split])
            );
        }
        if !future.is_empty() {
            let _ = write!(html, "Upcoming events average {:+.2}. ", mean(future));
        }
        let mut ranked = recent.to_vec();
        ranked.sort_by(|a, b| b.score.total_cmp(&a.score));
        for (label, sign) in [("Lifting", 1.), ("Dragging", -1.)] {
            for p in ranked
                .iter()
                .filter(|p| (p.score - average) * sign >= 0.2)
                .take(2)
            {
                let _ = write!(
                    html,
                    r#"<a href="{}">{label} · {:+.2} {}</a>"#,
                    href(p.row),
                    p.score,
                    esc(field(p.row, "title"))
                );
            }
            ranked.reverse();
        }
        html.push_str("Scores range from −1 to +1. Dots mark events and comments. Lines show period averages.");
    }

    pub(super) fn chart(&self, html: &mut String) {
        if self.pins.is_empty() && self.comments.is_empty() {
            return;
        }
        let now = Utc::now().timestamp();
        if !self.comments.is_empty() {
            let average = mean(&self.comments);
            let mood = if average >= 0.25 {
                "Positive"
            } else if average <= -0.25 {
                "Negative"
            } else {
                "Mixed"
            };
            let trend = match shift(&self.comments) {
                Some((_, d)) if d >= 0.2 => " · Warming",
                Some((_, d)) if d <= -0.2 => " · Cooling",
                Some(_) => " · Steady",
                None => "",
            };
            let _ = write!(
                html,
                r#"<div class="comment-mood">Comment mood <strong>{mood}{trend}</strong></div>"#
            );
        }
        html.push_str(r#"<figure class="company-sentiment"><details class="company-about"><summary>Sentiment over time</summary>"#);
        self.explanation(html, now);
        html.push_str("</details><figcaption>");
        for (series, label, kind) in [
            (&self.pins, "News", "news"),
            (&self.comments, "Comments", "comments"),
        ] {
            if !series.is_empty() {
                let _ = write!(
                    html,
                    r#"<span class="{kind}">{label} ({})</span>"#,
                    series.len()
                );
            }
        }
        html.push_str("</figcaption>");
        self.plot(html, now, false);
        html.push_str("</figure>");
    }

    fn plot(&self, html: &mut String, now: i64, spark: bool) {
        let mut domain = self.pins.iter().chain(&self.comments).map(|p| p.at);
        let Some(first) = domain.next() else { return };
        let (mut lo, mut hi) = domain.fold((first, first), |(lo, hi), at| (lo.min(at), hi.max(at)));
        let yearly = hi - lo >= 3 * 31_557_600;
        let news = buckets(&self.pins, yearly);
        let comments = buckets(&self.comments, yearly);
        for (at, _) in news.iter().chain(&comments) {
            lo = lo.min(*at);
            hi = hi.max(*at);
        }
        let (width, height, pad) = if spark {
            (104., 22., 3.)
        } else {
            (248., 112., 7.)
        };
        let x = |at: i64| {
            if lo == hi {
                width / 2.
            } else {
                pad + (at - lo) as f64 / (hi - lo) as f64 * (width - 2. * pad)
            }
        };
        let y = |score: f64| height / 2. - score * (height / 2. - pad);
        let _ = write!(
            html,
            r#"<svg viewBox="0 0 {width} {height}" aria-label="Sentiment"><path d="M0 {}h{width}"/>"#,
            height / 2.
        );
        if !spark && lo < now && now < hi {
            let _ = write!(
                html,
                r#"<path d="M{:.1} 0v{height}" stroke-dasharray="3 2"><title>Today</title></path>"#,
                x(now)
            );
        }
        for (series, line, kind) in [
            (&self.pins, news, "news"),
            (&self.comments, comments, "comments"),
        ] {
            if series.is_empty() {
                continue;
            }
            let _ = write!(html, r#"<g class="{kind}">"#);
            if line.len() > 1 {
                html.push_str(r#"<polyline points=""#);
                for (at, value) in line {
                    let _ = write!(html, "{:.1},{:.1} ", x(at), y(value));
                }
                html.push_str(r#""/>"#);
            }
            for p in series {
                let cx = x(p.at);
                let cy = y(p.score);
                if spark {
                    let _ = write!(html, r#"<circle cx="{cx:.1}" cy="{cy:.1}" r="2"/>"#);
                    continue;
                }
                let date = DateTime::from_timestamp(p.at, 0).unwrap().date_naive();
                let title = esc(field(p.row, "title"));
                let _ = write!(
                    html,
                    r#"<a href="{}"><circle cx="{cx:.1}" cy="{cy:.1}" r="3"><title>{date} · {:+.2} {title}</title></circle></a>"#,
                    href(p.row),
                    p.score
                );
            }
            html.push_str("</g>");
        }
        html.push_str("</svg>");
        if !spark {
            let fmt = if yearly { "%Y" } else { "%Y-%m" };
            let label = |t| {
                DateTime::from_timestamp(t, 0)
                    .unwrap()
                    .format(fmt)
                    .to_string()
            };
            let unit = if yearly { "Yearly" } else { "Monthly" };
            let _ = write!(
                html,
                r#"<small><span>{}</span><span>{unit} averages</span><span>{}</span></small>"#,
                label(lo),
                label(hi)
            );
        }
    }

    pub(super) fn products(&self, html: &mut String) {
        let mut groups: BTreeMap<String, Scores> = BTreeMap::new();
        let mut products = HashMap::new();
        for p in &self.pins {
            let name = field(p.row, "product").trim();
            if !name.is_empty() {
                let key = name.to_lowercase();
                products.insert(id(p.row), key.clone());
                groups.entry(key).or_default().pins.push(*p);
            }
        }
        if groups.is_empty() {
            return;
        }
        for p in &self.comments {
            if let Some(name) = products.get(&id(p.row))
                && let Some(group) = groups.get_mut(name)
            {
                group.comments.push(*p);
            }
        }
        let mut groups = groups.into_values().collect::<Vec<_>>();
        groups.sort_by_key(|g| std::cmp::Reverse((g.pins.len(), g.pins.last().map(|p| p.at))));
        html.push_str(r#"<section class="company-panel company-products"><details class="company-about"><summary>Major products</summary>Products are ranked by pin count. Open a product to see its news and comments.</details>"#);
        for (i, group) in groups.iter().enumerate() {
            if i == 5 {
                html.push_str(r#"<details class="products-more"><summary>Show more</summary>"#);
            }
            let mut names = BTreeMap::new();
            for p in &group.pins {
                *names.entry(field(p.row, "product")).or_insert(0) += 1;
            }
            let name = esc(names.into_iter().max_by_key(|(_, n)| *n).unwrap().0);
            let source = group
                .pins
                .iter()
                .rev()
                .find_map(|p| {
                    image_url(p.row).or_else(|| {
                        p.row["originalUrl"]
                            .as_str()
                            .filter(|u| safe_url(u))
                            .map(str::to_owned)
                    })
                })
                .or_else(|| {
                    group.pins.iter().find_map(|p| {
                        p.row["pictureUrl"]
                            .as_str()
                            .filter(|u| safe_url(u))
                            .map(str::to_owned)
                    })
                });
            html.push_str(
                r#"<details class="company-product"><summary><span class="product-picture">"#,
            );
            if let Some(src) = source {
                let _ = write!(
                    html,
                    r#"<img width="48" height="36" referrerpolicy="no-referrer" loading="lazy" alt="" src="{}">"#,
                    esc(&src)
                );
            }
            let n = group.pins.len();
            let unit = if n == 1 { "pin" } else { "pins" };
            let _ = write!(
                html,
                r#"</span><strong>{name}</strong><b>{:+.2}</b><small>{n} {unit}</small>"#,
                mean(&group.pins)
            );
            group.plot(html, 0, true);
            html.push_str("</summary>");
            group.chart(html);
            html.push_str("</details>");
        }
        if groups.len() > 5 {
            html.push_str("</details>");
        }
        html.push_str("</section>");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn periods_use_calendar_midpoints_and_keep_zero_scores() {
        let rows = json!({"pins":[{"at":0,"score":-0.5},{"at":86400,"score":0.5},{"at":2678400,"score":0.0},{"at":3660000,"score":null}]});
        let scores = Scores::new(&rows);
        assert_eq!(
            buckets(&scores.pins, false),
            vec![(1_339_200, 0.), (3_888_000, 0.)]
        );
        assert_eq!(buckets(&scores.pins, true), vec![(15_768_000, 0.)]);
    }
    #[test]
    fn groups_products_and_only_their_comments() {
        let data = json!({"pins":[
            {"id":1,"at":0,"score":-0.8,"title":"<unsafe>","product":"A"},
            {"id":2,"at":100000,"score":0.4,"title":"News","product":"a"},
            {"id":3,"at":200000,"score":0.3,"title":"C"}
        ],"comments":[{"id":1,"at":100,"score":-0.7},{"id":3,"at":200,"score":0.9}]});
        let scores = Scores::new(&data);
        let mut html = String::new();
        scores.products(&mut html);
        assert_eq!(html.matches("class=\"company-product\"").count(), 1);
        assert!(
            html.contains("2 pins") && html.contains("Comments (1)") && html.contains("Negative")
        );
        assert!(
            html.contains("/pin/1/unsafe")
                && !html.contains("<unsafe>")
                && !html.contains("/pin/3")
        );
    }
}

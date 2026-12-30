//! Calendar context shared by the first render and later timeline fragments.
use super::*;
use crate::api::calendar::{HOLIDAYS, data};
use chrono::Datelike;

fn marker(date: NaiveDate) -> String {
    let (glyph, planet) = [
        ('B', "Sun"),
        ('A', "Moon"),
        ('E', "Mars"),
        ('D', "Mercury"),
        ('F', "Jupiter"),
        ('C', "Venus"),
        ('G', "Saturn"),
    ][date.weekday().num_days_from_sunday() as usize];
    // Mean lunation at noon UTC, measured from the new moon on 2000-01-06 at 18:14 UTC.
    let epoch = NaiveDate::from_ymd_opt(2000, 1, 6).unwrap();
    let phase = (((date - epoch).num_days() as f64 - 374. / 1440.) / 29.530588853).rem_euclid(1.);
    let cos = (std::f64::consts::TAU * phase).cos();
    let name = [
        "New moon",
        "Waxing crescent",
        "First quarter",
        "Waxing gibbous",
        "Full moon",
        "Waning gibbous",
        "Last quarter",
        "Waning crescent",
    ][(phase * 8.).round() as usize % 8];
    let lit = (1. - cos) * 50.;
    let edge = u8::from(phase < 0.5);
    let terminator = u8::from((phase < 0.5) == (cos < 0.));
    let rx = cos.abs() * 16.;
    let weekday = date.format("%A");
    format!(
        r#"<button type="button" class="rail-marker" aria-label="{planet}, {weekday}, {name}, {lit:.0}% lit" aria-expanded="false" aria-controls="moon-{date}"><svg viewBox="0 0 32 32" aria-hidden="true"><path d="M16 0A16 16 0 0 {edge} 16 32A{rx:.2} 16 0 0 {terminator} 16 0Z" fill="currentColor" opacity=".22"/></svg><span aria-hidden="true">{glyph}</span></button><span class="moon-tip" id="moon-{date}" role="tooltip">{planet}<br>{weekday}<br>{name}, {lit:.0}% lit</span>"#
    )
}

fn catalog(stem: &str) -> &'static Value {
    data(stem).unwrap_or(&Value::Null)
}

fn translated<'a>(labels: &'a Value, name: &'a str) -> &'a str {
    labels[name]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(name)
}

fn chip(out: &mut String, class: &str, name: &str, text: &str, title: &str, marker: Option<i64>) {
    let lang = locale::current().unwrap_or("en");
    let attr = marker
        .map(|id| format!(r#" data-marker="{id}""#))
        .unwrap_or_default();
    let _ = write!(
        out,
        r#"<a class="day-chip {class}"{attr} title="{}" href="https://www.google.com/search?q={}&amp;hl={lang}" target="_blank" rel="noopener nofollow"><span>{}</span></a>"#,
        esc(title),
        component(name),
        esc(text)
    );
}

fn calendar_chips(out: &mut String, date: NaiveDate, md: &str, markers: &[&Value]) {
    let lang = locale::current().unwrap_or("en");
    let holidays = &HOLIDAYS["days"][date.year().to_string()][md];
    let labels = catalog(&format!("culturalDays.{lang}"));
    for m in markers {
        let name = field(m, "title");
        let lower = name.to_lowercase();
        if holidays.as_array().into_iter().flatten().any(|item| {
            field(
                &HOLIDAYS["defs"][item[0].as_str().unwrap_or_default()],
                "name",
            )
            .eq_ignore_ascii_case(name)
        }) {
            continue;
        }
        let astro = ["perihelion", "aphelion", "solstice", "equinox"]
            .iter()
            .any(|s| lower.contains(s));
        let class = if astro { "trivia" } else { "holiday" };
        let description = field(m, "description");
        chip(
            out,
            class,
            name,
            name,
            if description.is_empty() {
                name
            } else {
                description
            },
            Some(id(m)),
        );
    }
    for (i, item) in holidays.as_array().into_iter().flatten().enumerate() {
        let def = &HOLIDAYS["defs"][item[0].as_str().unwrap_or_default()];
        let name = field(def, "name");
        let text = translated(labels, name);
        let hue = i % 7;
        chip(out, &format!("holiday hue-{hue}"), name, text, text, None);
        for t in items(def, "traditions").iter().filter_map(Value::as_str) {
            let tradition = translated(labels, t);
            chip(
                out,
                &format!("tradition hue-{hue}"),
                t,
                tradition,
                &format!("{text} · {tradition}"),
                None,
            );
        }
    }
    let traditions = catalog("specialtyTraditions");
    let names = items(catalog("specialtyDays"), md);
    if let Some(day) = names
        .iter()
        .filter_map(Value::as_str)
        .min_by_key(|name| !traditions[*name].is_array())
    {
        let labels = catalog(&format!("specialtyDays.{lang}"));
        let title = names
            .iter()
            .filter_map(Value::as_str)
            .map(|name| translated(labels, name))
            .collect::<Vec<_>>()
            .join("\n");
        chip(
            out,
            "trivia specialty",
            day,
            translated(labels, day),
            &title,
            None,
        );
        let words = catalog("specialtyTraditions.labels");
        for t in items(traditions, day).iter().filter_map(Value::as_str) {
            let text = words[t][lang]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(t);
            chip(out, "tradition specialty", t, text, text, None);
        }
    }
    let history = &catalog("onThisDay")[md];
    let url = field(history, "url");
    if safe_url(url)
        && let Some(year) = history["year"].as_i64()
    {
        let text = esc(&format!("{year}: {}", field(history, "text")));
        let _ = write!(
            out,
            r#"<a class="day-chip history" target="_blank" rel="noopener nofollow" title="{text}" href="{}"><span>{text}</span></a>"#,
            esc(url)
        );
    }
}

pub(super) fn render(date: NaiveDate, today: NaiveDate, markers: &[&Value], empty: bool) -> String {
    let md = date.format("%m-%d").to_string();
    let delta = (date - today).num_days();
    let mut out = String::from(r#"<div class="rail">"#);
    if empty && date == today {
        let _ = write!(
            out,
            r#"<div class="today-dot"></div><div class="day-tags"><a class="day-chip date" href="/on-this-day/{md}">Today</a>"#
        );
    } else {
        let lang = locale::current().unwrap_or("en");
        let day_title = esc(locale::label(lang, "On this day"));
        let countdown = match delta.unsigned_abs() {
            0 => esc(locale::label(lang, "Today")),
            1 => format!("{delta} day"),
            2..=364 => format!("{delta} days"),
            _ => format!("{:.1} years", delta as f64 / 365.2425),
        };
        out.push_str(&marker(date));
        let _ = write!(
            out,
            r#"<div class="day-tags"><a class="day-chip date" href="/on-this-day/{md}" title="{day_title}"><time datetime="{date}">{}</time></a><span class="day-chip countdown" data-days="{delta}">{countdown}</span>"#,
            date.format("%m/%d/%Y")
        );
    }
    calendar_chips(&mut out, date, &md, markers);
    out.push_str("</div></div>");
    out
}

// A repeatable daily draw. Sending the key alongside the slot lets pages of
// the same date merge without losing the original pick when columns change.
pub(super) fn priority(p: &Value, today: NaiveDate, date: NaiveDate) -> String {
    let tagged = |name: &str| {
        items(p, "tags")
            .iter()
            .any(|t| field(t, "name").eq_ignore_ascii_case(name))
    };
    let num = |k: &str| p[k].as_f64().unwrap_or(0.).max(0.);
    let cap = num("companyMarketCap") / 1e10;
    let impact = num("marketImpact").min(10.);
    let cap_weight = if cap > 1. {
        (1. + (1. + cap.log10()) * 0.3).min(2.2)
    } else {
        1.
    };
    let lift =
        cap_weight * (1. + (impact - 2.).max(0.) * 0.5) * if tagged("Freebies") { 3. } else { 1. };
    let score = p["confidenceScore"].as_f64().unwrap_or(70.);
    let rumor = if tagged("Rumor") || tagged("Rumour") {
        0.4
    } else {
        1.
    };
    let weight = (1. + num("viewCount") + 3. * num("favoriteCount"))
        / (10. + num("impressionCount"))
        * (1. + (score - 70.) * 0.02).clamp(0.5, 1.6)
        * rumor
        * lift;
    let hash = format!("{today}:{date}:{}", id(p))
        .bytes()
        .fold(0x811c9dc5_u32, |h, c| {
            (h ^ c as u32).wrapping_mul(0x01000193)
        });
    let key = ((hash as f64 + 1.) / 4294967297.).ln() / weight;
    let sure = u8::from(impact >= 5. || tagged("Freebies"));
    format!("{sure},{lift:.3},{key:.5}")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rail_does_not_confuse_day_dates_or_chips() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        let marker = json!({"id":414,"title":"Solstice <see>","description":"\"><img onerror="});
        let h = render(d, d.succ_opt().unwrap(), &[&marker], false);
        for token in [
            "12/26/2026",
            "-1 day",
            "/on-this-day/12-26",
            "Saturday",
            "Kwanzaa",
            "data-marker=\"414\"",
            "Solstice &lt;see&gt;",
        ] {
            assert!(h.contains(token), "{token}");
        }
        assert!(!h.contains("<img"));
        assert!(render(d, d, &[], true).contains("today-dot"));
        assert!(render(d, d, &[], false).contains("rail-marker"));
    }
}

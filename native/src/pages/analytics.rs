use super::*;

mod components;
mod factory;
pub(super) use factory::placement as milestone_day;
mod product;
mod profiles;
mod reviews;
mod rubrics;
use rubrics::{performance, radar};

// Keep the projections in sync with the public read endpoints. Primary-key
// probes share the existing pin discussion statement and round trip.
pub(super) fn projection() -> String {
    let fields = crate::api::RESOURCES
        .iter()
        .filter(|(key, _)| !matches!(*key, "site-shape" | "outcome-photos"))
        .map(|(key, sql)| format!("'{key}',(SELECT jsonb_agg(x) FROM ({sql}) AS x)"))
        .collect::<Vec<_>>()
        .join(",");
    // Skip the cross-model scan for unrelated pins. Only public training metrics
    // and model names are projected, respecting the reader's blocks.
    let comparison = r#"CASE WHEN EXISTS(SELECT 1 FROM "PinModelTraining" WHERE "pinId"=$1) THEN
    (SELECT jsonb_agg(m) FROM (
      SELECT p.id AS "pinId",p.title AS name,to_char(p."utcStartDateTime" AT TIME ZONE 'UTC','YYYY-MM-DD') AS date,
        t."parametersBillions" AS params,t."trainingComputeFlop" AS compute,t."trainingDays" AS days,t.basis
      FROM "PinModelTraining" t JOIN "Pin" p ON p.id=t."pinId" WHERE p."utcDeletedDateTime" IS NULL
      AND NOT EXISTS(SELECT 1 FROM "CompanyBlock" b WHERE b."userId"=$2 AND b."companyId"=p."companyId")
      AND NOT EXISTS(SELECT 1 FROM "UserBlock" b WHERE (b."blockerId",b."blockedId") IN (($2,p."userId"),(p."userId",$2)))
      ORDER BY (p.id=$1) DESC,p."utcStartDateTime" DESC,p.id LIMIT 400
    ) m) END"#;
    let players = r#"EXISTS(SELECT 1 FROM "PinSteamApp" WHERE "pinId"=$1)"#;
    let industries = forecasts::sidebar::PROJECTION;
    let prices = components::PROJECTION;
    format!(
        "jsonb_build_object({fields},'comparison',{comparison},'steamPlayers',{players},'industries',{industries},'componentPrices',{prices})"
    )
}
fn heading(k: &str) -> &str {
    match k {
        "taste" => "Taste profile",
        "car-performance" => "Car performance rubric",
        "gas-car-performance" => "Car performance rubric",
        "aircraft-performance" => "Aircraft rubric",
        "game-performance" => "Game rubric",
        "llm-performance" => "Language model rubric",
        "video-performance" => "Video model rubric",
        "dining" => "Dining rubric",
        "hotel" => "Hotel rubric",
        "critic-reviews" => "Critic reviews",
        "candidates" => "Contenders",
        "competitors" => "Main competitors",
        "market-impact" => "Market impact",
        "model-training" => "Model training",
        "project" => "Project details",
        "factory" => "Factory capability",
        "dam" => "Dam",
        "energy" => "Energy",
        "power" => "Power",
        "game-info" => "Game details",
        "event-info" => "Event details",
        "datacenter" => "Data center",
        "purpose" => "Purpose",
        "pro-tips" => "Tips",
        "forecast" => "Chronopin prediction",
        "sales" => "Sales figures",
        "performance" => "Performance",
        _ => k,
    }
}
fn label(k: &str) -> String {
    let name = match k {
        "scale" => "Production scale",
        "technical" => "Technical capability",
        "efficiency" => "Resource efficiency",
        "supplyChain" => "Supply-chain contribution",
        "workforce" => "Workforce development",
        "abv" => "Alcohol by volume",
        "gwh" => "GWh",
        "assistance" => "Driver assist",
        "acclaim" => "Critic acclaim",
        "runway" => "Runway versatility",
        "comfort" => "Passenger comfort",
        "sqft" => "Area (ft²)",
        "kidsFriendly" => "Kids friendly",
        "capacityMw" => "Capacity (MW)",
        "h100Equivalents" => "H100 equivalents",
        "priceCurrency" => "Currency",
        "probability" => "Chronopin",
        "marketProbability" => "Market",
        "workTitle" | "competitorTitle" | "hardwareTitle" => "Pin",
        _ => {
            let mut title = String::new();
            for (i, ch) in k.chars().enumerate() {
                if i == 0 {
                    title.extend(ch.to_uppercase());
                } else if ch.is_ascii_uppercase() {
                    title.push(' ');
                    title.push(ch.to_ascii_lowercase());
                } else {
                    title.push(ch);
                }
            }
            return title;
        }
    };
    name.to_owned()
}
fn link(url: &str, name: &str) -> String {
    if safe_url(url) {
        format!(
            r#"<a target="_blank" rel="nofollow noopener noreferrer" href="{}">{}</a>"#,
            esc(url),
            esc(name)
        )
    } else {
        esc(name)
    }
}
fn scalar(v: &Value) -> String {
    match v {
        Value::String(s) => esc(s),
        Value::Bool(b) => if *b { "Yes" } else { "No" }.into(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}
fn source(out: &mut String, v: &Value) {
    if safe_url(field(v, "sourceUrl")) {
        let _ = write!(out, "<p>{}</p>", link(field(v, "sourceUrl"), "Source"));
    }
}
pub(super) fn axes(k: &str) -> &'static [&'static str] {
    match k {
        "factory" => &[
            "scale",
            "automation",
            "technical",
            "efficiency",
            "supplyChain",
            "workforce",
        ],
        "taste" => &[
            "aroma",
            "bitterness",
            "sweetness",
            "astringency",
            "umami",
            "pungent",
            "coolness",
        ],
        "hotel" => &[
            "rooms",
            "service",
            "location",
            "cleanliness",
            "value",
            "acclaim",
        ],
        "dining" => &["food", "service", "ambience", "value", "acclaim"],
        "aircraft-performance" => &[
            "range",
            "capacity",
            "efficiency",
            "speed",
            "runway",
            "comfort",
        ],
        "game-performance" => &[
            "gameplay", "story", "visuals", "audio", "content", "polish", "acclaim",
        ],
        "car-performance" => &[
            "range",
            "charging",
            "acceleration",
            "assistance",
            "space",
            "value",
            "kidsFriendly",
        ],
        "gas-car-performance" => &[
            "power",
            "acceleration",
            "economy",
            "handling",
            "space",
            "value",
            "kidsFriendly",
        ],
        "llm-performance" => &[
            "reasoning",
            "coding",
            "context",
            "price",
            "speed",
            "modalities",
        ],
        "video-performance" => &[
            "resolution",
            "duration",
            "audio",
            "control",
            "speed",
            "realism",
        ],
        _ => &[],
    }
}
fn bar(out: &mut String, name: &str, n: f64, max: f64, suffix: &str) {
    let width = (100. * n / max).clamp(0., 100.);
    let _ = write!(
        out,
        r#"<div class="pin-bar"><span>{}</span><b>{n}{}{}</b><div><i style="width:{width:.2}%"></i></div></div>"#,
        esc(name),
        if suffix.is_empty() || suffix == "%" {
            ""
        } else {
            " "
        },
        esc(suffix)
    );
}
fn stock_panel(out: &mut String, pin: &Value, auth: bool) -> bool {
    let mut groups = [String::new(), String::new(), String::new()];
    let mut panels = String::new();
    for (i, row) in items(pin, "stocks").iter().enumerate() {
        let Some(symbol) = crate::extra::stocks::normalize(field(row, "symbol")) else {
            continue;
        };
        let group = match field(row, "relation") {
            "company" => 0,
            "supplier" => 2,
            _ => 1,
        };
        let name = esc(field(row, "name"));
        let _ = write!(
            groups[group],
            r#"<button type="button" aria-expanded="false" aria-controls="stock-{i}" title="{name}" dir="ltr"><b>{symbol}</b><span data-quote="{symbol}"></span></button>"#
        );
        let _ = write!(
            panels,
            r#"<div class="insight" data-price="{symbol}" id="stock-{i}" hidden><strong>{name}</strong>"#
        );
        let note = field(row, "note");
        if !note.is_empty() {
            let _ = write!(panels, "<p>{}</p>", esc(note));
        }
        if let Some(price) = row["startPrice"].as_f64() {
            let _ = write!(
                panels,
                "<p>Start price · <time>{}</time> <b>${price:.2}</b></p>",
                esc(field(row, "startDay"))
            );
        }
        let _ = write!(
            panels,
            r#"<div class="stock-links"><a href="/search?q=ticker%3A{symbol}">View {symbol} pins</a><a href="https://finance.yahoo.com/quote/{}/" target="_blank" rel="noopener noreferrer nofollow">Yahoo Finance ↗</a></div>"#,
            symbol.replace('.', "-")
        );
        if auth {
            let _ = write!(panels, r#"<div data-move-list="{symbol}"></div>"#);
        }
        panels.push_str(r#"<div data-prices><button type="button">Load chart</button><span role="status"></span></div></div>"#);
    }
    if panels.is_empty() {
        return false;
    }
    let _ = write!(
        out,
        r#"<section data-stock-alerts="{}" aria-label="Stocks">"#,
        id(pin)
    );
    for (label, buttons) in ["Company", "Related", "Suppliers"].into_iter().zip(groups) {
        if !buttons.is_empty() {
            let _ = write!(
                out,
                r#"<div class="stock-group"><h3>{label}</h3>{buttons}</div>"#
            );
        }
    }
    out.push_str(&panels);
    out.push_str("</section>");
    true
}

pub(super) use profiles::{after_text, before_title};
pub(super) fn after_title(pin: &Value, signals: &Value) -> String {
    let mut out = String::new();
    let auth = signin::has_credentials();
    let markets = market_panels(pin, auth);
    out.push_str(&markets);
    profiles::predictions(&mut out, pin, &signals["analytics"]);
    let has_stocks = stock_panel(&mut out, pin, auth);
    if auth && (!markets.is_empty() || has_stocks) {
        out.push_str(r#"<script defer src="/assets/alerts.js"></script>"#);
    }
    if !items(pin, "series").is_empty() {
        let _ = write!(
            out,
            r#"<section class="insight" data-series="{}"><h2>Historical data</h2><button type="button">Load chart</button><span role="status"></span></section>"#,
            id(pin)
        );
    }
    if signals["analytics"]["steamPlayers"] == true {
        let _ = write!(
            out,
            r#"<div data-steam-players="{}" hidden></div><script defer src="/assets/steam-players.js?v={}"></script>"#,
            id(pin),
            asset_version()
        );
    }
    out
}

#[test]
fn player_charts_only_load_for_pins_with_steam_apps() {
    let pin = json!({"id": 71});
    let chart = after_title(&pin, &json!({"analytics":{"steamPlayers":true}}));
    assert!(chart.contains(r#"data-steam-players="71" hidden"#));
    assert!(chart.contains("/assets/steam-players.js?v="));
    for signals in [Value::Null, json!({"analytics":{"steamPlayers":false}})] {
        assert!(!after_title(&pin, &signals).contains("steam-players"));
    }
}

pub(super) fn render(pin: &Value, signals: &Value) -> String {
    let data = &signals["analytics"];
    let mut out = String::new();
    let earnings = items(pin, "tags")
        .iter()
        .any(|tag| field(tag, "name").eq_ignore_ascii_case("Earnings"));
    if earnings {
        let _ = write!(
            out,
            r#"<section hidden data-earnings="{}" aria-labelledby="earnings-heading"></section>"#,
            id(pin)
        );
    }
    let compare = !items(data, "comparison").is_empty()
        || items(pin, "categories").iter().any(|v| v == "AI")
        || items(pin, "tags")
            .iter()
            .any(|v| matches!(field(v, "name"), "AI" | "AI Models" | "Video Generation"))
        || !items(data, "llm-performance").is_empty()
        || !items(data, "video-performance").is_empty();
    for row in items(data, "game-info") {
        product::game_info(&mut out, row);
    }
    components::render(&mut out, pin, data);
    product::sales(&mut out, items(data, "sales"));
    if compare {
        let _ = write!(
            out,
            r#"<div data-model-pin="{}" data-models="{}"></div>"#,
            id(pin),
            esc(&json!(items(data, "comparison")).to_string())
        );
    }
    for k in [
        "taste",
        "performance",
        "car-performance",
        "gas-car-performance",
        "game-performance",
        "aircraft-performance",
        "video-performance",
        "llm-performance",
        "factory",
        "dining",
        "hotel",
        "critic-reviews",
    ] {
        if k == "performance" && profiles::election(pin) {
            continue;
        }
        if k == "llm-performance" {
            out.push_str(&service_status::mount(pin));
        }
        if k == "factory" {
            for row in items(data, k) {
                factory::render(&mut out, &row["profile"]);
            }
            forecasts::sidebar::render(&mut out, pin, items(data, "industries"));
            continue;
        }
        for row in items(data, k) {
            rubrics::panel(&mut out, k, row, pin);
        }
    }
    if earnings || compare || !items(pin, "stocks").is_empty() || !items(pin, "series").is_empty() {
        let _ = write!(
            out,
            r#"<script defer src="/assets/series.js?v={}"></script>"#,
            asset_version()
        );
    }
    out
}

#[test]
fn earnings_widgets_load_only_on_earnings_pins() {
    let earnings = render(&json!({"id":23,"tags":[{"name":"Earnings"}]}), &json!({}));
    assert!(earnings.contains(r#"data-earnings="23""#));
    assert!(earnings.contains("/assets/series.js?v="));
    let other = render(&json!({"id":24,"tags":[{"name":"Business"}]}), &json!({}));
    assert!(!other.contains("data-earnings"));
    assert!(!other.contains("/assets/series.js"));
}

#[test]
fn chart_units_and_untrusted_inputs() {
    let data = json!({"analytics":{"sales":[{"metric":"units","value":20},{"metric":"units","value":5},{"metric":"revenue","value":5000,"currency":"EUR"}],"hotel":[{"rooms":4,"reviews":[{"quote":"<img>","url":"javascript:bad"}]}],"performance":[{"charts":[{"title":"<unsafe>","bars":[{"label":"<x>","value":5}]}]}],"forecast":[{"probability":62}]}});
    let p = json!({"id":7,"series":[{}]});
    let html = render(&p, &data) + &after_title(&p, &data);
    for snippet in [
        "25.00%",
        "4/5",
        "n/a",
        "&lt;img&gt;",
        "&lt;unsafe&gt;",
        "62%",
        "data-series=\"7\"",
    ] {
        assert!(html.contains(snippet), "{snippet}");
    }
    assert!(!html.contains("javascript:"));
    assert!(!html.contains("fill-opacity"));
    assert_eq!(render(&Value::Null, &Value::Null), "");
}

fn cited_markets(pin: &Value) -> impl Iterator<Item = (String, Url)> + '_ {
    let mut seen = std::collections::HashSet::new();
    std::iter::once(field(pin, "sourceUrl"))
        .chain(items(pin, "references").iter().map(|r| field(r, "url")))
        .filter_map(move |raw| {
            let key = crate::extra::market_key(raw)?;
            if !seen.insert(key.clone()) {
                return None;
            }
            Some((key, Url::parse(raw.trim()).ok()?))
        })
}

// Reserve two rows per exchange so the live updates do not move the next card.
pub(super) fn card_markets(out: &mut String, pin: &Value) {
    let mut refs = cited_markets(pin).take(2).peekable();
    if refs.peek().is_none() {
        return;
    }
    let _ = write!(
        out,
        r#"<div class="card-markets" data-market-pin="{}">"#,
        id(pin)
    );
    for (key, url) in refs {
        let source = match key.split_once(':').map(|k| k.0) {
            Some("k") => "Kalshi",
            Some("u") => "Polymarket US",
            _ => "Polymarket",
        };
        let _ = write!(
            out,
            r#"<a class="card-market" data-odds-url="{0}" href="{0}" target="_blank" rel="noopener nofollow"><span class="market-label"><svg width="12" height="12" viewBox="0 0 24 24" aria-hidden="true"><path d="m3 17 6-6 4 4 8-8M15 7h6v6" stroke="currentColor" stroke-width="2" fill="none"/></svg><span></span><b>{source}</b></span><span class="leaders"></span></a>"#,
            esc(url.as_str())
        );
    }
    out.push_str("</div>");
}

pub(super) fn market_panels(pin: &Value, auth: bool) -> String {
    let mut out = String::new();
    for (key, url) in cited_markets(pin).take(4) {
        if out.is_empty() {
            let _ = write!(
                out,
                r#"<section class="insight" data-market-pin="{}"><h2>Market odds</h2>"#,
                id(pin)
            );
        }
        let _ = write!(
            out,
            r#"<div class="market-row">{}<div data-odds-url="{}"></div>"#,
            link(url.as_str(), url.host_str().unwrap_or("Market")),
            esc(url.as_str())
        );
        if auth && key.len() <= 200 {
            let _ = write!(
                out,
                r#"<div data-move-list="{}" data-market></div>"#,
                esc(&key)
            );
        }
        out.push_str("</div>");
    }
    if !out.is_empty() {
        out.push_str("</section>");
    }
    out
}
#[test]
fn card_markets_reserve_space_only_for_two_distinct_supported_references() {
    let mut html = String::new();
    card_markets(
        &mut html,
        &json!({"id":45,"sourceUrl":"javascript:alert(1)"}),
    );
    assert!(html.is_empty());
    card_markets(
        &mut html,
        &json!({"id":45,"sourceUrl":"https://kalshi.com/markets/test","references":[{"url":"https://kalshi.com/markets/test"},{"url":"https://polymarket.com/event/final?one=1&two=2"},{"url":"https://polymarket.us/event/another"}]}),
    );
    assert_eq!(html.matches("data-odds-url").count(), 2);
    assert!(html.contains("Kalshi") && html.contains("Polymarket"));
    assert!(html.contains("one=1&amp;two=2") && !html.contains("another"));
    assert!(html.ends_with("</a></div>"));
}
#[test]
fn ticker_pills_group_stocks_and_keep_alerts_scoped() {
    let mut html = String::new();
    let pin = json!({"id":42,"stocks":[
        {"symbol":"AMZN","relation":"related","name":"Amazon","startPrice":258.45},
        {"symbol":"$ant","relation":"company","name":"<Anthropic>"},
        {"symbol":"NVDA","relation":"supplier"},
        {"symbol":"not valid"}
    ]});
    assert!(stock_panel(&mut html, &pin, true));
    assert_eq!(html.matches("aria-expanded=\"false\"").count(), 3);
    assert_eq!(html.matches("data-move-list=").count(), 3);
    assert!(html.find(">Company<").unwrap() < html.find(">Related<").unwrap());
    assert!(html.contains(">Suppliers<") && html.contains("&lt;Anthropic&gt;"));
    assert!(html.contains(r#"data-quote="ANT""#) && html.contains("$258.45"));
    html.clear();
    assert!(stock_panel(&mut html, &pin, false));
    assert!(!html.contains("data-move-list"));
    html.clear();
    assert!(!stock_panel(
        &mut html,
        &json!({"stocks":[{"symbol":"!"}]}),
        false
    ));
    assert!(html.is_empty());
}

#[test]
fn scoped_market_controls() {
    let p = json!({"id":42,"sourceUrl":"https://polymarket.com/event/example","references":[{"url":"https://polymarket.com/event/example"},{"url":"https://kalshi.com/markets/kx-series"},{"url":"https://evil.example/event/no"}]});
    let html = market_panels(&p, true);
    assert_eq!(html.matches("data-odds-url").count(), 2);
    assert!(html.contains("p:example") && html.contains("k:KX-SERIES"));
    assert!(!html.contains("evil.example"));
    assert!(!market_panels(&p, false).contains("data-move-list"));
}

#[test]
fn models_are_scoped() {
    let data = json!({"analytics":{"comparison":[{"pinId":3,"name":"<bad>","params":3}]}});
    let html = render(&json!({"id":3}), &data);
    assert!(!html.contains("<details") && !html.contains("Load chart"));
    assert!(
        html.contains("data-model-pin=") && html.contains("&lt;bad&gt;") && !html.contains("<bad>")
    );
    assert!(
        render(&json!({"id":1,"tags":[{"name":"AI Models"}]}), &Value::Null)
            .contains("/assets/series.js")
    );
}

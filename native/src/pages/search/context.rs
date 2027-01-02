use super::*;
mod executives;
mod sentiment;

// One account, one person and one company can each have a profile beside the search.
// Ambiguous searches still return all matches without choosing a profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Subject {
    User,
    Person,
    Company,
    Ticker,
}

pub(super) fn subjects(query: &str) -> Vec<(Subject, String)> {
    if query.len() > 2048 {
        return vec![];
    }
    let (mut users, mut people, mut companies) = (vec![], vec![], vec![]);
    for part in terms(query) {
        let (key, value) = if let Some(user) = part.strip_prefix('@') {
            ("user", user)
        } else if let Some(symbol) = part
            .strip_prefix('$')
            .filter(|s| s.starts_with(|c: char| c.is_ascii_alphabetic()))
        {
            ("ticker", symbol)
        } else if let Some(pair) = part.split_once(':') {
            pair
        } else {
            continue;
        };
        let (bucket, kind, name) = match key.to_ascii_lowercase().as_str() {
            "user" => (
                &mut users,
                Subject::User,
                value.trim().trim_start_matches('@'),
            ),
            "person" => (&mut people, Subject::Person, value.trim()),
            "company" => (&mut companies, Subject::Company, value.trim()),
            "ticker" => (&mut companies, Subject::Ticker, value.trim()),
            _ => continue,
        };
        if !name.is_empty() {
            bucket.push((kind, name.to_owned()));
        }
    }
    [users, people, companies]
        .into_iter()
        .filter(|v| v.len() == 1)
        .flatten()
        .collect()
}

// Outgoing blocks keep only the name and ID the viewer can already see on
// their block list. Incoming blocks never return a profile.
const SEARCH_USER: &str = r#"
SELECT CASE WHEN EXISTS(SELECT FROM "UserBlock" WHERE "blockerId"=$1 AND "blockedId"=u.id)
    THEN jsonb_build_object('id',u.id,'name',u."userName",'blocked',true)
    ELSE jsonb_build_object(
    'id',u.id,'name',u."userName",'pictureUrl',u."pictureUrl",'description',left(u.about,1000),
    'followers',(SELECT count(*) FROM "Follow" f JOIN "User" a ON a.id=f."followerId"
        WHERE f."followeeId"=u.id AND f."utcDeletedDateTime" IS NULL AND a."utcDeletedDateTime" IS NULL),
    'following',(SELECT count(*) FROM "Follow" f JOIN "User" a ON a.id=f."followeeId"
        WHERE f."followerId"=u.id AND f."utcDeletedDateTime" IS NULL AND a."utcDeletedDateTime" IS NULL),
    'followed',EXISTS(SELECT FROM "Follow" WHERE "followerId"=$1 AND "followeeId"=u.id AND "utcDeletedDateTime" IS NULL)
) END FROM "User" u
WHERE u."userName" IN ($2::text::citext, ('@'||$2)::citext) AND u."utcDeletedDateTime" IS NULL
AND NOT EXISTS(SELECT FROM "UserBlock" WHERE "blockerId"=u.id AND "blockedId"=$1)"#;

const SEARCH_PERSON: &str = r#"
SELECT row_to_json(p) FROM (
    SELECT id,name,slug,office,party,"photoUrl",description FROM "Person"
    WHERE lower(name)=lower($1::text) OR slug=lower($1::text) LIMIT 1
) p"#;

const SEARCH_COMPANY: &str = r#"
WITH matches AS MATERIALIZED (
    SELECT id,name,description,"logoUrl","wikiUrl","tickerSymbol","parentCompanyId" FROM "Company"
    WHERE CASE WHEN $3::bool THEN upper("tickerSymbol")=upper($2::text) ELSE name=$2::text::citext END
    LIMIT 2
)
SELECT jsonb_build_object(
    'id',c.id,'name',c.name,'description',left(c.description,1000),'logo',c."logoUrl",
    'wiki',c."wikiUrl",'ticker',c."tickerSymbol",'parent',parent.name,
    'followers',(SELECT count(*) FROM "CompanyFollow" WHERE "companyId"=c.id AND "utcDeletedDateTime" IS NULL),
    'followed',EXISTS(SELECT FROM "CompanyFollow" WHERE "companyId"=c.id AND "userId"=$1 AND "utcDeletedDateTime" IS NULL)
) FROM matches c LEFT JOIN "Company" parent ON parent.id=c."parentCompanyId"
    AND NOT EXISTS(SELECT FROM "CompanyBlock" WHERE "userId"=$1 AND "companyId"=parent.id)
WHERE (SELECT count(*) FROM matches)=1
AND NOT EXISTS(SELECT FROM "CompanyBlock" WHERE "userId"=$1 AND "companyId"=c.id)"#;

async fn profiles(app: &App, people: Vec<(Subject, String)>, viewer: i32) -> String {
    if people.is_empty() {
        return String::new();
    }
    let mut profiles = Vec::new();
    // Start this alongside the normal page query. A slow optional lookup
    // should never turn a working results page into a timeout or error.
    let lookup = async {
        let Ok(db) = app.db().await else { return };
        for (kind, name) in people {
            let row = match kind {
                Subject::Person => db.query_opt(SEARCH_PERSON, &[&name]).await,
                Subject::User => db.query_opt(SEARCH_USER, &[&viewer, &name]).await,
                _ => {
                    db.query_opt(
                        SEARCH_COMPANY,
                        &[&viewer, &name, &(kind == Subject::Ticker)],
                    )
                    .await
                }
            };
            if let Ok(Some(row)) = row
                && let Ok(data) = row.try_get::<_, Value>(0)
            {
                profiles.push((kind, data));
            }
        }
        // Preserve primary profiles if the optional chart query times out.
        for (kind, data) in &mut profiles {
            if *kind != Subject::User
                && let Ok(subject) = i32::try_from(id(data))
                && let Ok(row) = db
                    .query_one(
                        include_str!("context/insights.sql"),
                        &[&subject, &viewer, &(*kind == Subject::Person)],
                    )
                    .await
                && let Ok(value) = row.try_get::<_, Value>(0)
            {
                data["insights"] = value;
            }
        }
    };
    let _ = tokio::time::timeout(std::time::Duration::from_millis(200), lookup).await;
    profiles
        .iter()
        .map(|(kind, data)| subject_card(data, *kind, viewer))
        .collect()
}

pub(super) async fn search_context(app: &App, query: &str, viewer: i32) -> String {
    if query.len() > 2048 {
        return String::new();
    }
    let mut tags = Vec::new();
    let mut text = Vec::new();
    let mut named = false;
    for term in terms(query) {
        if let Some((key, value)) = term.split_once(':') {
            match key.to_ascii_lowercase().as_str() {
                "tag" | "category" if !value.trim().is_empty() => {
                    tags.push(value.trim().to_lowercase())
                }
                "person" | "user" | "company" | "ticker" => named = true,
                _ => {}
            }
        } else if term.starts_with(['@', '$']) {
            named = true;
        } else {
            text.push(term);
        }
    }
    let (mut html, charts) = tokio::join!(
        profiles(app, subjects(query), viewer),
        tokio::time::timeout(
            std::time::Duration::from_millis(200),
            forecasts::sidebar::search(app, &tags)
        )
    );
    if !named {
        special::elections::sidebar(&mut html, &text.join(" "));
    }
    if let Ok(Ok(charts)) = charts {
        html.push_str(&charts);
    }
    if html.is_empty() {
        html
    } else {
        format!(r#"<div class="search-context">{html}</div>"#)
    }
}

pub(super) fn subject_card(data: &Value, kind: Subject, viewer: i32) -> String {
    let name = field(data, "name");
    let label = esc(name);
    let n = id(data);
    if n <= 0 || name.is_empty() {
        return String::new();
    }
    if kind == Subject::Person {
        let slug = field(data, "slug");
        if slug.is_empty() {
            return String::new();
        }
        let mut html = format!(
            r#"<section class="company-panel search-person" data-subject="people"><a href="/person/{}">"#,
            component(slug)
        );
        if let Some(photo) = people::portrait(data) {
            let _ = write!(
                html,
                r#"<img width="40" height="40" src="{}" loading="lazy" referrerpolicy="no-referrer" alt="">"#,
                esc(&photo)
            );
        }
        let _ = write!(html, r#"<span><strong>{label}</strong>"#);
        let line = ["office", "party"]
            .map(|key| field(data, key).trim())
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        if !line.is_empty() {
            let _ = write!(html, "<small>{}</small>", esc(&line));
        }
        html.push_str(r#"</span><span aria-hidden="true">↗</span></a>"#);
        let description = field(data, "description").trim();
        if !description.is_empty() {
            let _ = write!(html, "<p>{}</p>", esc(description));
        }
        sentiment::Scores::new(&data["insights"]).chart(&mut html);
        html.push_str("</section>");
        return html;
    }
    let user = kind == Subject::User;
    let own = user && n == i64::from(viewer);
    let blocked = user && data["blocked"] == true;
    let group = if user { "users" } else { "companies" };
    let info = &data["insights"];
    let mut html = parents(data);
    let _ = write!(
        html,
        r#"<section class="relation search-profile" data-subject="{group}"><h2>"#
    );
    if user {
        let initial = name
            .trim_start_matches('@')
            .chars()
            .next()
            .unwrap_or('@')
            .to_uppercase()
            .to_string();
        let _ = write!(
            html,
            r#"<span class="search-initial" aria-hidden="true">{}</span><a href="/search?q={}">{label}</a>"#,
            esc(&initial),
            component(&format!("user:{name}"))
        );
        if viewer > 0 && !own {
            let _ = write!(
                html,
                r#"<button type="button" class="user-menu" data-user-action="/api/users/{n}/block" data-author-id="{n}" data-author-name="{label}" data-blocked="{blocked}" aria-haspopup="menu" aria-expanded="false" aria-label="More actions" title="More actions">{}</button>"#,
                pin_card::dots()
            );
        }
    } else {
        let logo = field(data, "logo");
        if logo.starts_with("https://") && safe_url(logo) {
            let _ = write!(
                html,
                r#"<img width="24" height="24" alt="" referrerpolicy="no-referrer" loading="lazy" src="{}">"#,
                esc(logo)
            );
        }
        let _ = write!(
            html,
            r#"<a href="/company/{}">{label}</a>"#,
            component(&topic_slug(name))
        );
        let wiki = field(data, "wiki");
        if Url::parse(wiki).is_ok_and(|url| {
            url.scheme() == "https"
                && url
                    .host_str()
                    .is_some_and(|host| host == "wikipedia.org" || host.ends_with(".wikipedia.org"))
        }) {
            let _ = write!(
                html,
                r#"<a class="search-wiki" href="{}" aria-label="Wikipedia" target="_blank" rel="noreferrer">W</a>"#,
                esc(wiki)
            );
        }
    }
    html.push_str("</h2>");
    if blocked {
        html.push_str("<p>Blocked</p></section>");
        return html;
    }
    let description = field(data, "description").trim();
    if !description.is_empty() {
        let tag = if user { "blockquote" } else { "p" };
        let _ = write!(html, "<{tag}>{}</{tag}>", esc(description));
    }
    let ticker = crate::extra::stocks::normalize(field(data, "ticker"));
    let scores = sentiment::Scores::new(info);
    if !user {
        if let Some(symbol) = &ticker {
            let _ = write!(
                html,
                r#"<a class="search-symbol" href="/search?q=ticker%3A{symbol}">${symbol}</a>"#
            );
        }
        scores.chart(&mut html);
    }
    let count = data["followers"].as_u64().unwrap_or_default();
    let unit = if count == 1 { "follower" } else { "followers" };
    let _ = write!(html, r#"<div class="search-social"><span>{count} {unit}"#);
    if let Some(following) = data["following"].as_u64() {
        let _ = write!(html, " · {following} following");
    }
    html.push_str("</span>");
    if !own {
        if user {
            html.push_str(&navigation::contact(
                n,
                name,
                field(data, "pictureUrl"),
                viewer > 0,
            ));
        }
        if viewer > 0 {
            let (verb, caption) = if data["followed"] == true {
                ("DELETE", "Unfollow")
            } else {
                ("POST", "Follow")
            };
            let _ = write!(
                html,
                r#"<button type="button" data-relation="/api/{group}/{n}/follow" data-method="{verb}">{caption}</button>"#
            );
        } else {
            html.push_str(r#"<a class="nav-action" href="/login" data-login>Follow</a>"#);
        }
    }
    html.push_str(r#"</div><span role="status"></span></section>"#);
    if !user {
        if let Some(symbol) = ticker {
            stock(&mut html, &symbol);
        }
        scores.products(&mut html);
        executives::panel(&mut html, items(info, "executives"));
    }
    html
}

fn parents(data: &Value) -> String {
    let ancestors = items(&data["insights"], "parents");
    let immediate = [json!({"name":field(data,"parent")})];
    let ancestors = if ancestors.is_empty() {
        &immediate[..]
    } else {
        ancestors
    };
    let mut html = String::new();
    for company in ancestors {
        let name = field(company, "name").trim();
        if name.is_empty() {
            continue;
        }
        let term = format!("company:\"{}\"", name.replace(['"', '“', '”'], ""));
        let _ = write!(html, r#"<a href="/search?q={}"><span>"#, component(&term));
        let logo = field(company, "logo");
        if logo.starts_with("https://") && safe_url(logo) {
            let _ = write!(
                html,
                r#"<img loading="lazy" referrerpolicy="no-referrer" width="32" height="32" alt="" src="{}">"#,
                esc(logo)
            );
        }
        let _ = write!(html, "</span>{}</a>", esc(name));
    }
    if html.is_empty() {
        return html;
    }
    let heading = if ancestors.len() == 1 {
        "Parent company"
    } else {
        "Parent companies"
    };
    format!(r#"<section class="company-panel company-parents"><h2>{heading}</h2>{html}</section>"#)
}

fn stock(html: &mut String, symbol: &str) {
    let _ = write!(
        html,
        r#"<figure class="company-stock" data-company-stock="{symbol}" hidden>
    <figcaption><strong>${symbol}</strong><span><b></b><small></small></span></figcaption>
    <svg viewBox="-144 -32 800 248" tabindex="0" role="img" aria-label="{symbol} closing prices">
      <path class="stock-area"/><path class="stock-line"/>
      <g visibility="hidden"><line y1="10" y2="140"/><circle r="5"/></g>
      <text x="30" y="24" text-anchor="end"></text><text x="30" y="148" text-anchor="end"></text>
      <text x="46" y="198"></text><text x="632" y="198" text-anchor="end"></text>
    </svg>
    <div><button type="button" data-days="31">1M</button><button type="button" data-days="183">6M</button><button type="button" data-days="366">1Y</button></div>
    </figure>"#
    );
}

#[cfg(test)]
mod user_menu_tests {
    use super::*;

    #[test]
    fn only_other_members_see_user_actions_and_blocked_profiles_are_minimal() {
        let row = json!({"id":43,"name":"@Jo","description":"private-bio","blocked":true});
        let result = subject_card(&row, Subject::User, 1);
        assert!(result.contains(r#"data-blocked="true""#));
        assert!(result.contains(r#"aria-haspopup="menu""#));
        for private in ["private-bio", "/messages", "/follow", "followers"] {
            assert!(!result.contains(private));
        }
        for viewer in [0, 43] {
            assert!(!subject_card(&row, Subject::User, viewer).contains("user-menu"));
        }
    }
}

#[test]
fn named_person_shows_profile_but_never_company_controls() {
    assert_eq!(
        subjects(r#"person:"Jane Doe" tag:AI"#),
        [(Subject::Person, "Jane Doe".into())]
    );
    assert!(subjects("person:A person:B").is_empty());
    let row = json!({"id":19,"name":"<Jane>","slug":"jane-doe","office":"Governor","party":"Independent","photoUrl":"javascript:bad","description":"<script>", "insights":{"pins":[{"id":45,"score":0.3,"at":1730000000}]}});
    let html = subject_card(&row, Subject::Person, 18);
    assert!(html.contains("/person/jane-doe"));
    assert!(html.contains("Governor · Independent"));
    assert!(html.contains("&lt;Jane&gt;"));
    assert!(
        !html.contains("javascript:") && !html.contains("<script>") && !html.contains("Follow")
    );
    assert!(html.contains("company-sentiment"));
}

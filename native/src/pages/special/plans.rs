use super::*;

static COPY: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/plans.json")).expect("plan messages")
});
const SCRIPT: &str = r#"<script defer src="/assets/plans.js"></script>"#;
pub(super) async fn script() -> Response {
    asset("text/javascript; charset=utf-8", include_str!("plans.js"))
}
fn text(key: &str) -> String {
    let lang = locale::current().unwrap_or("en");
    esc(COPY[lang][key]
        .as_str()
        .or_else(|| COPY["en"][key].as_str())
        .unwrap_or(key))
}

#[derive(Default)]
struct Plan {
    enabled: bool,
    customer: bool,
    active: bool,
    renews: bool,
    adfree: bool,
    prepaid: bool,
    date: Option<String>,
    admin: bool,
}
impl Plan {
    async fn load(db: &deadpool_postgres::Object, user: i32, kind: &str) -> Result<Self> {
        let table = match kind {
            "premium" => "PremiumSubscription",
            "heavy" => "HeavyUserPlan",
            "adfree" => "AdFreeSubscription",
            _ => return Err(StatusCode::BAD_REQUEST),
        };
        let sql = format!(
            r#"SELECT u.role='admin',s."stripeCustomerId" IS NOT NULL,
            s.status IN ('active','trialing','past_due') AS recurring,
            s."cancelAtPeriodEnd",s."currentPeriodEnd">now() AS current,
            s."currentPeriodEnd"::date::text,
            (SELECT max("utcEndDateTime")::date::text FROM "PrepaidPlan"
             WHERE "userId"=u.id AND plan IN ($2,'bundle') AND "utcEndDateTime">now() AND $2<>'heavy')
            FROM "User" u LEFT JOIN "{table}" s ON s."userId"=u.id WHERE u.id=$1"#
        );
        let row = db
            .query_one(&sql, &[&user, &kind])
            .await
            .map_err(db_error)?;
        let admin: bool = row.get(0);
        let recurring = row.get::<_, Option<bool>>(2).unwrap_or(false);
        let prepaid: Option<String> = row.get(6);
        let (active, adfree) = if kind == "heavy" {
            let active = recurring || row.get::<_, Option<bool>>(4).unwrap_or(false);
            (active, active)
        } else {
            let access = db
                .query_one(include_str!("../../../sql/access.sql"), &[&user])
                .await
                .map_err(db_error)?;
            (
                access.get(if kind == "premium" { 1usize } else { 0usize }),
                access.get(0),
            )
        };
        Ok(Self {
            enabled: std::env::var("STRIPE_SECRET_KEY").is_ok_and(|v| !v.trim().is_empty()),
            customer: row.get(1),
            active,
            adfree,
            admin,
            renews: recurring && !row.get::<_, Option<bool>>(3).unwrap_or(false),
            prepaid: prepaid.is_some(),
            date: prepaid.or_else(|| row.get(5)),
        })
    }
    fn button(&self, out: &mut String, path: &str, option: &str, key: &str) {
        let label = text(key);
        let disabled = if self.enabled { "" } else { " disabled" };
        let _ = write!(
            out,
            r#"<button type="button" data-bill="{path}" data-option="{option}"{disabled}>{label}</button>"#
        );
    }
    fn choices(&self, out: &mut String, product: &str, keys: [&str; 3]) {
        let path = format!("/api/{product}/checkout");
        self.button(out, &path, "usd", keys[0]);
        if locale::current() == Some("zh") {
            self.button(out, &path, "cny", keys[1]);
            self.button(out, &path, "wechat", keys[2]);
        }
    }
    fn status(&self, out: &mut String, kind: &str) {
        if !self.active && !(kind == "premium" && self.admin) {
            return;
        }
        let label = match kind {
            "heavy" => "heavy.activeTitle",
            "premium" if self.admin => "premium.onAdmin",
            "premium" => "premium.on",
            _ => "profile.adFreeActive",
        };
        let _ = write!(out, "<strong>{}</strong>", text(label));
        if let Some(end) = &self.date {
            let label = if self.renews {
                "premium.renews"
            } else {
                "premium.ends"
            };
            let _ = write!(out, "<p>{}</p>", text(label).replace("{date}", &esc(end)));
        }
    }
    fn finish(&self, out: &mut String) {
        if !self.enabled {
            let _ = write!(out, "<p>{}</p>", text("heavy.comingSoon"));
        }
        let _ = write!(
            out,
            r#"<p role="status" data-opening="{}" data-failed="{}"></p></div>{SCRIPT}"#,
            text("heavy.opening"),
            text("premium.checkoutError")
        );
    }
}
pub(in crate::pages) async fn profile(
    out: &mut String,
    db: &deadpool_postgres::Object,
    id: i32,
) -> Result<()> {
    let plan = Plan::load(db, id, "adfree").await?;
    let _ = write!(
        out,
        r#"<div class="profile-panel plan-controls" data-billing><h2>{}</h2>"#,
        text("profile.adFreeLabel")
    );
    plan.status(out, "adfree");
    if !plan.active {
        let _ = write!(out, "<p>{}</p>", text("profile.adFreeHint"));
        plan.choices(
            out,
            "billing",
            [
                "profile.adFreeSubscribe",
                "profile.adFreeSubscribeCny",
                "profile.adFreeSubscribeWechat",
            ],
        );
    } else if plan.prepaid && locale::current() == Some("zh") {
        plan.button(
            out,
            "/api/billing/checkout",
            "wechat",
            "profile.adFreeSubscribeWechat",
        );
    }
    if plan.customer {
        plan.button(out, "/api/billing/portal", "", "profile.adFreeManage");
    }
    plan.finish(out);
    Ok(())
}
fn comparison(out: &mut String) {
    let _ = write!(
        out,
        r#"<h2>{}</h2><div class="plan-table" tabindex="0" role="region" aria-label="{}"><table><thead><tr><td></td>"#,
        text("premium.compareTitle"),
        text("premium.compareTitle")
    );
    for k in ["Free", "AdFree", "Premium", "Bundle"] {
        let _ = write!(
            out,
            r#"<th scope="col">{}<small>{}</small></th>"#,
            text(&format!("premium.plan{k}")),
            text(&format!("premium.price{k}"))
        );
    }
    out.push_str("</tr></thead><tbody>");
    for (name, enabled) in [
        ("rowBrowse", [true; 4]),
        ("rowAds", [false, true, false, true]),
        ("rowMoves", [false, false, true, true]),
        ("rowPnl", [false, false, true, true]),
        ("rowAlerts", [false, false, true, true]),
    ] {
        let _ = write!(
            out,
            r#"<tr><th scope="row">{}</th>"#,
            text(&format!("premium.{name}"))
        );
        for yes in enabled {
            let (sym, key) = if yes {
                ("✓", "premium.included")
            } else {
                ("—", "premium.notIncluded")
            };
            let _ = write!(
                out,
                r#"<td><span aria-hidden="true">{sym}</span><span class="sr">{}</span></td>"#,
                text(key)
            );
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table></div>");
}
fn sign_in(out: &mut String, route: &str, key: &str) {
    let _ = write!(
        out,
        r#"<a class="plan-login" href="{}">{}</a>"#,
        signin::link("/login", route),
        text(key)
    );
}
fn heavy_options(out: &mut String, plan: &Plan, user: i32) {
    let _ = write!(
        out,
        r#"<div class="plan-controls" data-billing><h2>{}</h2>"#,
        text("heavy.choosePay")
    );
    plan.status(out, "heavy");
    if !plan.renews {
        out.push_str(r#"<div class="plan-pair">"#);
        for (k, price, option, button) in [
            ("month", "$5", "month", "buyMonth"),
            ("sub", "$4", "subscription", "buySub"),
        ] {
            if plan.active && k == "sub" {
                continue;
            }
            let _ = write!(
                out,
                r#"<article><h3>{}</h3><p><b>{price}</b> {}</p><ul>"#,
                text(&format!("heavy.{k}Name")),
                text(&format!("heavy.{k}Unit"))
            );
            for i in 1..=3 {
                let _ = write!(out, "<li>{}</li>", text(&format!("heavy.{k}P{i}")));
            }
            out.push_str("</ul>");
            if user <= 0 {
                sign_in(out, "/heavy-use", "heavy.signIn");
            } else {
                let key = if plan.active {
                    "heavy.addMonth".to_string()
                } else {
                    format!("heavy.{button}")
                };
                plan.button(out, "/api/billing/heavy/checkout", option, &key);
                if locale::current() == Some("zh") {
                    if k == "sub" {
                        plan.button(
                            out,
                            "/api/billing/heavy/checkout",
                            "subscription-cny",
                            "heavy.buySubCny",
                        );
                    } else {
                        plan.button(
                            out,
                            "/api/billing/heavy/checkout",
                            "month-wechat",
                            "heavy.buyMonthWechat",
                        );
                    }
                }
            }
            out.push_str("</article>");
        }
        out.push_str("</div>");
    }
    if plan.customer {
        plan.button(out, "/api/billing/heavy/portal", "", "heavy.manage");
    }
    if user > 0 {
        plan.finish(out)
    } else {
        out.push_str("</div>")
    }
}
pub(super) async fn page(
    State(app): State<App>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
) -> Result<Html<String>> {
    let premium = uri.path() == "/premium";
    let user = crate::auth::viewer(&app, &headers).await?;
    let title = text(if premium {
        "premium.title"
    } else {
        "heavy.metaTitle"
    });
    let heading = text(if premium {
        "premium.heroTitle"
    } else {
        "heavy.heading"
    });
    let intro = text(if premium {
        "premium.heroSub"
    } else {
        "heavy.intro"
    });
    let mut out = format!(
        r#"<section class="plan-page{extra}"><div class="plan-intro"><strong>{title}</strong><h1>{heading}</h1><p>{intro}</p></div>"#,
        extra = if premium { "" } else { " heavy" }
    );
    let plan = if user > 0 {
        Plan::load(
            &app.db().await?,
            user,
            if premium { "premium" } else { "heavy" },
        )
        .await?
    } else {
        Plan::default()
    };
    if !premium {
        heavy_options(&mut out, &plan, user);
        let _ = write!(out, "<h2>{}</h2>", text("heavy.whatYouGet"));
    }
    let perks = if premium {
        ["premium.perkMoves", "premium.perkPnl", "premium.perkAlerts"]
    } else {
        ["heavy.perk1", "heavy.perk2", "heavy.perk3"]
    };
    out.push_str(r#"<div class="plan-perks">"#);
    for k in perks {
        let _ = write!(
            out,
            "<article><h2>{}</h2><p>{}</p></article>",
            text(&format!("{k}Title")),
            text(&format!("{k}Text"))
        );
    }
    out.push_str("</div>");
    if premium {
        let _ = write!(
            out,
            r#"<p class="plan-record"><a href="/predictions">{}</a></p>"#,
            text("premium.trackRecord")
        );
        comparison(&mut out);
        if user <= 0 {
            sign_in(&mut out, "/premium", "premium.signIn");
        } else {
            let db = app.db().await?;
            out.push_str(r#"<div class="plan-controls" data-billing>"#);
            plan.status(&mut out, "premium");
            if !plan.active && !plan.admin {
                plan.choices(
                    &mut out,
                    "premium",
                    ["premium.go", "premium.goCny", "premium.goWechat"],
                );
                if !plan.adfree {
                    let _ = write!(out, "<p>{}</p>", text("premium.bundleSave"));
                    plan.choices(
                        &mut out,
                        "bundle",
                        [
                            "premium.bundleGo",
                            "premium.bundleGoCny",
                            "premium.bundleGoWechat",
                        ],
                    );
                }
            } else if plan.prepaid && locale::current() == Some("zh") {
                plan.button(
                    &mut out,
                    "/api/premium/checkout",
                    "wechat",
                    "premium.addMonthWechat",
                );
            }
            if plan.customer {
                plan.button(&mut out, "/api/premium/portal", "", "premium.manage");
            }
            plan.finish(&mut out);
            let rows=db.query(r#"SELECT "traderName",count(*) FROM "TraderPosition" GROUP BY 1 ORDER BY 2 DESC,1 LIMIT 100"#,&[]).await.map_err(db_error)?;
            if !rows.is_empty() {
                let _ = write!(
                    out,
                    r#"<h2>{}</h2><ul class="plan-traders">"#,
                    text("premium.investors")
                );
                for row in rows {
                    let name = row.get::<_, &str>(0);
                    let _ = write!(
                        out,
                        r#"<li><a href="/search?q={}">{}</a> · {}</li>"#,
                        component(&format!("person:\"{name}\"")),
                        esc(name),
                        row.get::<_, i64>(1)
                    );
                }
                out.push_str("</ul>");
            }
        }
    } else {
        let _ = write!(out, "<h2>{}</h2>", text("heavy.questions"));
        for i in 1..=4 {
            let _ = write!(
                out,
                "<details><summary>{}</summary><p>{}</p></details>",
                text(&format!("heavy.faq{i}q")),
                text(&format!("heavy.faq{i}a"))
            );
        }
    }
    out.push_str("</section>");
    Ok(doc(&title, "", &out))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plans_preserve_destination_and_never_offer_an_active_subscription_twice() {
        let mut html = String::new();
        heavy_options(&mut html, &Plan::default(), 0);
        assert!(html.contains("/login?redirect=%2Fheavy-use") && !html.contains("data-bill="));
        html.clear();
        heavy_options(
            &mut html,
            &Plan {
                active: true,
                enabled: true,
                customer: true,
                renews: true,
                ..Plan::default()
            },
            1,
        );
        assert!(html.contains("/api/billing/heavy/portal") && !html.contains("/checkout"));
    }
    #[test]
    fn translated_plans_have_complete_labels() {
        assert_eq!(COPY.as_object().unwrap().len(), 16);
        for (language, labels) in COPY.as_object().unwrap() {
            for key in COPY["en"].as_object().unwrap().keys() {
                assert!(
                    labels[key].as_str().is_some_and(|v| !v.is_empty()),
                    "{language}.{key}"
                );
            }
        }
    }
}

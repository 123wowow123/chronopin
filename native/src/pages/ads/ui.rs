pub(crate) fn controls(admin: bool) -> String {
    let (filter, detail, button) = if admin {
        (
            r#"<form id="ad-filter" class="filters"><label>View<select name="status"><option value="">Review queue</option><option value="draft">Drafts</option><option value="in_review">In review</option><option value="active">Live</option><option value="paused">Paused</option><option value="completed">Finished</option></select></label><label>Owner ID<input name="userId" type="number" min="1"></label><button>Find</button></form>"#,
            r#"<label>Owner ID (default is you)<input type="number" name="userId" min="1"></label><label>Impressions<input type="number" min="1000" max="1000000" step="1000" name="impressions" value="1000" required></label><label>Price in cents<input type="number" min="1" name="priceCents" value="1" required></label><label>Status<select name="status"><option value="draft">Draft</option><option value="in_review">In review</option><option value="active">Live</option><option value="paused">Paused</option><option value="completed">Finished</option></select></label><p>Admin campaigns bypass checkout. Selecting Live publishes this campaign.</p>"#,
            "Save campaign",
        )
    } else {
        (
            "",
            r#"<label>Package<select name="package"><option value="1000">1,000 views · $5</option><option value="5000">5,000 views · $10</option><option value="monthly">15,000 views · $20 monthly</option><option value="custom">Custom · $1.75 per thousand</option></select></label><label hidden>Custom views<input name="impressions" type="number" min="10000" max="1000000" step="1000" value="10000"></label><p>Save a draft first. Payment and review are separate steps.</p>"#,
            "Save draft",
        )
    };
    format!(
        r#"<div id="campaigns" data-admin="{admin}">{filter}<button type="button" id="ad-new">New campaign</button>
 <form id="creative" hidden><h2>Campaign details</h2><label>Headline<input name="title" required maxlength="60"></label>
 <label>Description<textarea name="body" maxlength="140"></textarea></label>
 <label>Destination<input name="url" type="url" required placeholder="https://"></label>
 {detail}<label><input type="checkbox" role="switch" name="autoTranslate" checked> Enable translations</label><button disabled>{button}</button></form>
 <p role="status" id="ad-message"></p><div id="ad-list"></div>
 </div><script defer src="/assets/advertiser.js"></script>"#
    )
}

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
            r#"<label class="ad-picture">Picture (optional)<input type="file" name="picture" accept="image/jpeg,image/png,image/webp,image/heic,image/heif,.heic,.heif"><small>Up to 5 MB · JPG, PNG, WebP or HEIC</small></label>
            <fieldset class="ad-packages"><legend>Choose a package</legend>
            <label><input type="radio" name="package" value="1000" checked><span><strong>1,000 views</strong><small>$5 once</small></span></label>
            <label><input type="radio" name="package" value="5000"><span><strong>5,000 views</strong><small>$10 once</small></span></label>
            <label><input type="radio" name="package" value="custom"><span><strong>Custom</strong><small>$1.75 per 1,000</small></span></label>
            <label><input type="radio" name="package" value="monthly"><span><strong>15,000 views</strong><small>$20 per month</small></span></label>
            </fieldset><label hidden>Custom views<input name="impressions" type="number" min="10000" max="1000000" step="1000" value="10000" disabled required><small>10,000 to 1,000,000 in steps of 1,000</small></label>
            <p id="price-note"></p>"#,
            "Save for later",
        )
    };
    let heading = if admin { "Campaigns" } else { "Your ads" };
    let pay = if admin {
        ""
    } else {
        r#"<button type="submit" id="ad-pay">Continue to checkout</button><button type="submit" id="ad-wechat" hidden>WeChat Pay</button>"#
    };
    let (open, close) = if admin {
        (String::new(), "")
    } else {
        let base = std::env::var("NEXT_PUBLIC_THUMB_URL_PREFIX")
            .ok()
            .filter(|prefix| {
                prefix.starts_with("https://") && !prefix.contains(['"', '<', '>', '&'])
            })
            .unwrap_or_else(|| "https://img.chronopin.com/thumb/".into());
        (
            format!(
                r#"<div class="ad-editor"><aside id="ad-preview" aria-label="Preview of your ad" aria-live="polite" data-images="{base}adimg/">
            <div class="ad-preview-top"><strong data-preview-caption></strong><button type="button" id="sample-report">View sample report</button></div>
            <dialog aria-labelledby="report-title" id="sample-dialog"><header><h2 id="report-title">Sample tracking report</h2><button type="button">Close</button></header>
            <p>Illustrative data for the selected package</p><div data-report></div></dialog>
            <div class="preview-options" role="group" aria-label="Preview format">
            <button type="button" aria-pressed="true" aria-controls="preview-row">Timeline &amp; map</button>
            <button type="button" aria-pressed="false" aria-controls="preview-guide">Guides</button></div>
            <div class="preview-label">Timeline, pins and map</div>
            <a id="preview-row" class="ad-preview-row" target="_blank" rel="noopener noreferrer"></a>
            <div class="preview-label">Restaurant, product and car guides</div>
            <a id="preview-guide" class="ad-preview-guide" target="_blank" rel="noopener noreferrer"></a>
        </aside>"#
            ),
            "</div>",
        )
    };
    format!(
        r#"<div id="campaigns" data-admin="{admin}">{filter}<button type="button" id="ad-new">New campaign</button>
 {open}<form id="creative" hidden><h2>Campaign details</h2><label>Headline <small data-count="title"></small><input name="title" required maxlength="60"></label>
 <label>Text (optional) <small data-count="body"></small><input name="body" maxlength="140"></label>
 <label>Destination URL<input name="url" type="url" required placeholder="https://"></label>
 {detail}<label><input type="checkbox" role="switch" name="autoTranslate" checked> Auto-translate the headline and text</label><div class="ad-form-actions"><button type="submit" id="ad-save" disabled>{button}</button>{pay}<button type="button" id="ad-cancel">Cancel</button></div></form>{close}
 <p role="status" id="ad-message"></p><h2 id="campaign-heading">{heading}</h2><div id="ad-list" aria-labelledby="campaign-heading" aria-busy="true"></div>
 </div><script defer src="/assets/advertiser.js"></script>"#
    )
}

#[test]
fn ad_preview_is_only_in_the_advertiser_editor() {
    let html = controls(false);
    assert!(html.contains("ad-preview-row") && html.contains("ad-preview-guide"));
    assert!(!html.contains("data-placement"));
    assert!(!controls(true).contains("ad-preview"));
}

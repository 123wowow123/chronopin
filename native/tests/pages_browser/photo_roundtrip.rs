//! Optional real browser-to-API checks. Requires a disposable, seeded media
//! fixture with page users, a menu on 994001, and a local object store.
use super::*;

fn open(c: &mut Chrome, width: i32) -> Result<()> {
    c.resize(width, 844)?;
    let url = format!("{}pin/994001/first-page", c.base);
    c.call("Page.navigate", json!({"url":url}))?;
    c.wait("document.readyState==='complete' && !!document.querySelector('#reviews .photo-stars') && !!document.querySelector('[data-rate-dish=Soup]')")?;
    Ok(())
}

async fn reviews(client: &reqwest::Client, base: &str, token: &str, item: &str) -> Result<Value> {
    Ok(client
        .get(format!("{base}api/pins/994001/reviews{item}"))
        .bearer_auth(token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}

#[tokio::test]
#[ignore = "requires Chrome, a disposable restaurant fixture and a local blob emulator"]
async fn photo_and_review_delivery() -> Result<()> {
    let Ok(port) = env::var("CHRONOPIN_MEDIA_TEST_PORT") else {
        return Ok(());
    };
    let blob: u16 = env::var("CHRONOPIN_BLOB_TEST_PORT")?.parse()?;
    let password = env::var("CHRONOPIN_FIXTURE_PASSWORD")?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let mut c = Chrome::launch(port.parse()?)?;
    c.media_port = Some(blob);
    let login = client
        .post(format!("{}auth/local", c.base))
        .json(&json!({"email":"adminpages@example.invalid","password":password}))
        .send()
        .await?
        .error_for_status()?
        .json::<Value>()
        .await?;
    let token = login["token"].as_str().ok_or("Missing fixture session")?;
    c.call(
        "Network.setCookie",
        json!({"url":c.base,"name":"token","value":token,"httpOnly":true,"path":"/"}),
    )?;
    c.call(
        "Page.addScriptToEvaluateOnNewDocument",
        json!({"source":include_str!("photo_roundtrip.js")}),
    )?;
    for item in ["", "?item=Soup"] {
        let before = reviews(&client, &c.base, token, item).await?;
        assert!(
            !before["reviews"]
                .as_array()
                .ok_or("Missing reviews")?
                .iter()
                .any(|r| r["mine"] == true),
            "Use a fresh restaurant fixture"
        );
    }
    open(&mut c, 390)?;
    // A browser without a HEIC codec needs the authenticated JPEG preview
    // before it can place tags. Build a portrait without any external media.
    let portrait = heic_rs::Image::zeroed(32, 64, heic_rs::PixelLayout::Rgb8, 2048).unwrap();
    let heic = heic_rs::encode(&portrait, &heic_rs::EncodeOptions::lossless()).unwrap();
    c.eval(&format!("tap('.reader-show');camera({})", json!(heic)))?;
    c.wait("q('[data-region-editor] img').naturalHeight===64")?;
    assert_eq!(c.eval("q('[data-region-editor] img').naturalWidth")?, 32);
    c.eval("tap('[data-photo-cancel]')")?;
    let caption = format!("orientation-{}", rand::random::<u32>());
    c.eval(&format!(
        "camera().then(()=>{{q('input[name=caption]').value='{caption}';return true}})"
    ))?;
    c.wait("q('[data-region-editor] img').naturalHeight===2304")?;
    assert_eq!(c.eval("q('[data-region-editor] img').naturalWidth")?, 1152);
    c.eval("q('.reader-library .photo-stage').dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true}));const select=q('.photo-tag-actions select');select.value='Soup';select.dispatchEvent(new Event('change'));tap('[data-tag-add]');dropNext();tap('.photo-submit button')")?;
    // The server really saves the upload before we simulate a lost reply.
    c.wait("window.lost===201 && !q('.reader-library fieldset').disabled")?;
    c.eval("window.saving=true;tap('.photo-submit button')")?;
    c.wait("!window.saving && document.querySelector('.reader-library')?.open")?;
    let photos = client
        .get(format!("{}api/pins/994001/photos", c.base))
        .bearer_auth(token)
        .send()
        .await?
        .error_for_status()?
        .json::<Vec<Value>>()
        .await?;
    let copies = photos
        .iter()
        .filter(|p| p["caption"] == caption)
        .collect::<Vec<_>>();
    assert_eq!(copies.len(), 1, "replayed upload created a duplicate");
    let saved = copies[0];
    assert_eq!(saved["width"], 1024);
    assert_eq!(saved["height"], 2048);
    assert_eq!(saved["tags"][0]["item"], "Soup");
    let file = saved["blobName"].as_str().ok_or("Missing uploaded image")?;
    let raw = client
        .get(format!("http://127.0.0.1:{blob}/thumb/{file}"))
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    let image = image::load_from_memory(&raw)?.to_rgb8();
    assert_eq!(image.dimensions(), (1024, 2048));
    assert!(image.get_pixel(512, 200)[0] > 200 && image.get_pixel(512, 1800)[2] > 200);
    c.eval(&format!(
        "tap('.reader-library-grid button:has(img[alt=\"{caption}\"])')"
    ))?;
    c.wait(
        "document.querySelector('.reader-viewer article:not([hidden]) img')?.naturalHeight===2048",
    )?;
    for width in [390, 1440] {
        c.resize(width, 844)?;
        c.wait("(()=>{const a=q('.reader-viewer article:not([hidden])'),r=a.querySelector('img').getBoundingClientRect(),b=a.querySelector('.photo-tag').getBoundingClientRect();return Math.abs((b.left-r.left)/r.width-.35)<.002 && Math.abs((b.top-r.top)/r.height-.35)<.002})()")?;
    }
    c.eval("q('.reader-viewer').close();q('.reader-library').close()")?;
    client
        .delete(format!("{}api/pins/994001/photos/{}", c.base, saved["id"]))
        .bearer_auth(token)
        .send()
        .await?
        .error_for_status()?;
    println!("Oriented JPEG, persisted normalized region, resize, replay and removal passed");
    for (width, item) in [(390, "?item=Soup"), (1440, "")] {
        open(&mut c, width)?;
        if !item.is_empty() {
            c.eval("tap('[data-rate-dish=Soup]')")?;
            c.wait("!!q('#dish-reviews form .photo-stars')")?;
        }
        c.eval("startReview('First',4); dropNext(); submitReview()")?;
        c.wait("window.lost===200 && !reviewForm()?.closest('[aria-busy=true]') && !reviewForm()?.querySelector('[type=submit],button:not([type])')?.disabled")?;
        let first = reviews(&client, &c.base, token, item).await?;
        let initial = &first["reviews"][0]["photos"][0]["id"];
        assert!(initial.is_number());
        c.eval("submitReview()")?;
        // Pin reviews reload the entire page. Wait for the rating controls
        // to hydrate, since the saved thumbnails are already in the HTML.
        c.wait("document.readyState==='complete' && !!window.reviewForm?.()?.querySelector('.photo-stars') && !!reviewForm().querySelector('[data-attached]:not([hidden])')")?;
        let confirmed = reviews(&client, &c.base, token, item).await?;
        let row = &confirmed["reviews"][0];
        assert_eq!(row["comment"], "First");
        assert_eq!(row["photos"].as_array().unwrap().len(), 1);
        assert_eq!(row["photos"][0]["id"], *initial);
        c.eval("reviewForm().querySelector('[data-attached] button').click();startReview('Updated',5);dropNext();submitReview()")?;
        c.wait("window.lost===200 && !reviewForm()?.closest('[aria-busy=true]') && !reviewForm()?.querySelector('[type=submit],button:not([type])')?.disabled")?;
        c.eval("submitReview()")?;
        c.wait("document.readyState==='complete' && !!window.reviewForm?.()?.querySelector('.photo-stars') && !!reviewForm().querySelector('[data-attached]:not([hidden])')")?;
        let updated = reviews(&client, &c.base, token, item).await?;
        let row = &updated["reviews"][0];
        assert_eq!(row["comment"], "Updated");
        assert_eq!(row["stars"], 5);
        assert_eq!(row["photos"].as_array().unwrap().len(), 1);
        assert_ne!(row["photos"][0]["id"], *initial);
        assert_eq!(
            c.eval("reviewForm().scrollWidth<=reviewForm().clientWidth+1")?,
            true
        );
        if item.is_empty() {
            c.eval("window.confirm=()=>true;tap('#reviews [data-request=remove] button')")?;
            c.wait("document.readyState==='complete' && !!document.querySelector('#reviews .photo-stars') && !q('#reviews [data-request=remove]')")?;
        } else {
            c.eval("tap('[data-remove-review]')")?;
            c.wait("!!q('#dish-reviews [data-remove-review]')?.hidden")?;
        }
        let gone = reviews(&client, &c.base, token, item).await?;
        assert!(
            !gone["reviews"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["mine"] == true)
        );
        println!("Saved, edited, replaced and removed review with replayed requests at {width}px");
    }
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    Ok(())
}

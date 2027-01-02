//! Compare real desktop and phone renders to reviewed screenshots.
//! See tests/visual/README.md for updating baselines locally.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{RgbImage, imageops::FilterType};

fn differences(expected: &RgbImage, actual: &RgbImage) -> (f64, usize) {
    // Compare 8px neighborhoods to tolerate OS font smoothing. Also check
    // local blocks so a missing button can't disappear in a large page average.
    let (w, h) = actual.dimensions();
    let (w, h) = (w.div_ceil(8), h.div_ceil(8));
    let sample = |im| image::imageops::resize(im, w, h, FilterType::Triangle);
    let a = sample(expected);
    let b = sample(actual);
    let cols = w.div_ceil(8);
    let mut blocks = vec![0usize; (cols * h.div_ceil(8)) as usize];
    let mut sum = 0;
    for (x, y, pixel) in a.enumerate_pixels() {
        let delta = pixel
            .0
            .into_iter()
            .zip(b.get_pixel(x, y).0)
            .map(|(l, r)| l.abs_diff(r) as usize)
            .sum::<usize>()
            / 3;
        sum += delta;
        if delta > 22 {
            blocks[((y / 8) * cols + x / 8) as usize] += 1;
        }
    }
    (
        sum as f64 / (w * h) as f64,
        blocks.into_iter().max().unwrap_or(0),
    )
}

fn matches(expected: &RgbImage, actual: &RgbImage) -> bool {
    if expected.dimensions() != actual.dimensions() {
        return false;
    }
    let (mean, hot) = differences(expected, actual);
    mean <= 2.5 && hot <= 26
}

#[test]
fn detects_missing_button_and_layout_changes() {
    let mut before = RgbImage::from_pixel(390, 844, image::Rgb([245; 3]));
    let after = before.clone();
    assert!(matches(&before, &after));
    for x in 30..165 {
        for y in 20..64 {
            before.put_pixel(x, y, image::Rgb([25, 90, 197]));
        }
    }
    assert!(!matches(&before, &after));
    assert!(!matches(&before, &RgbImage::new(320, 844)));
}

fn compare(c: &mut Chrome, name: &str) -> Result<bool> {
    let shot = c.call(
        "Page.captureScreenshot",
        json!({"format":"png","fromSurface":true}),
    )?;
    let bytes = STANDARD.decode(shot["data"].as_str().ok_or("empty screenshot")?)?;
    let actual = image::load_from_memory(&bytes)?.into_rgb8();
    let reference = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/visual")
        .join(format!("{name}.png"));
    if env::var("UPDATE_VISUAL").as_deref() == Ok("1") && env::var_os("CI").is_none() {
        fs::write(reference, bytes)?;
        return Ok(true);
    }
    let expected = image::open(&reference)?.into_rgb8();
    if matches(&expected, &actual) {
        return Ok(true);
    }
    let report = env::var_os("VISUAL_REPORT")
        .map(PathBuf::from)
        .unwrap_or_else(|| env::temp_dir().join("visual-diffs"));
    fs::create_dir_all(&report)?;
    fs::write(report.join(format!("{name}-actual.png")), bytes)?;
    fs::copy(reference, report.join(format!("{name}-expected.png")))?;
    if expected.dimensions() == actual.dimensions() {
        let (mean, hot) = differences(&expected, &actual);
        eprintln!("{name}: mean difference {mean:.2}, busiest block {hot}/64");
        let diff = RgbImage::from_fn(actual.width(), actual.height(), |x, y| {
            let a = actual.get_pixel(x, y);
            let b = expected.get_pixel(x, y);
            image::Rgb(std::array::from_fn(|i| {
                a[i].abs_diff(b[i]).saturating_mul(3)
            }))
        });
        diff.save(report.join(format!("{name}-diff.png")))?;
    }
    eprintln!("Review {name} in {}", report.display());
    Ok(false)
}

#[tokio::test]
#[ignore = "requires Chrome and the disposable browser database"]
async fn responsive_screenshots() -> Result<()> {
    let server = fixture::layout().await?;
    let mut c = Chrome::launch(server.port)?;
    c.call("Page.bringToFront", json!({}))?;
    c.call("Emulation.setScrollbarsHidden", json!({"hidden":true}))?;
    let mut failures = Vec::new();
    for (page, ready) in [
        ("login", "input[type=password]"),
        ("advertise", ".ad-days button"),
        ("premium", "#membership"),
        ("notifications", ".notice-day"),
        ("profile/notifications", "[data-ticker-form]"),
    ] {
        if page == "notifications" {
            let reader=reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).build()?
                .post(format!("{}auth/local",c.base))
                .json(&json!({"email":"readerpages@example.invalid","password":env::var("CHRONOPIN_FIXTURE_PASSWORD")?}))
                .send().await?.error_for_status()?.json::<Value>().await?;
            let token = reader["token"].as_str().ok_or("missing test reader")?;
            c.call("Network.setCookie",json!({"url":c.base,"name":"token","value":token,"httpOnly":true,"path":"/","sameSite":"Lax"}))?;
        }
        for (width, height, theme) in [(1440, 900, "light"), (390, 844, "dark")] {
            c.resize(width, height)?;
            c.call(
                "Emulation.setEmulatedMedia",
                json!({"features":[{"name":"prefers-color-scheme","value":theme}]}),
            )?;
            c.call("Page.navigate", json!({"url":format!("{}{page}",c.base)}))?;
            c.wait(&format!("location.pathname==='/{page}' && document.readyState==='complete' && !!document.querySelector('{ready}') && document.documentElement.dataset.theme==='{theme}'"))?;
            if page == "advertise" {
                c.wait("document.querySelector('.advertise figure img').naturalWidth>0")?;
            }
            if page == "notifications" {
                c.wait("!!document.querySelector('main .notice-filter form span') && document.querySelectorAll('.notice-day').length===4")?;
            }
            c.eval(include_str!("visual.js"))?;
            let name = format!("{}-{width}", page.replace('/', "-"));
            assert_eq!(
                c.eval("document.documentElement.scrollWidth<=innerWidth")?,
                true,
                "overflow at {name}"
            );
            if !compare(&mut c, &name)? {
                failures.push(name);
            }
        }
    }
    assert!(failures.is_empty(), "Screenshot changes: {failures:?}");
    Ok(())
}

#[tokio::test]
#[ignore = "requires Chrome and disposable fixture data"]
async fn highlight_row_sizes() -> Result<()> {
    let server = fixture::layout().await?;
    let mut c = Chrome::launch(server.port)?;
    c.call("Page.navigate", json!({"url":format!("{}login",c.base)}))?;
    c.wait("!!document.querySelector('input[type=password]') && document.readyState==='complete'")?;
    // Use actual server markup and bundled styles with a long title, views, date and pills.
    c.eval(r#"(async()=>{
      const list=await fetch('/timeline-highlights').then(r=>r.text());
      const content=document.createElement('main');
      document.querySelector("main").replaceWith(content);
      content.innerHTML='<aside>'+list+'</aside>';
      const side=content.querySelector('aside');
      side.id='size-test';
      const item=side.querySelector('.panel-info');
      if(!item)throw Error('Missing new pins fixture');
      const title=item.firstElementChild;
      title.title=title.textContent='Whispers of Time (美顺与长生) Premieres';
      const time=item.querySelector('.panel-time');
      time.innerHTML='<span data-views="42">28 views</span> · <b>+200%</b> · <time title="Started 4 days ago">4d ago</time>';
      item.querySelector('.panel-places')?.remove();
      item.insertAdjacentHTML('beforeend','<span class="panel-places"><span>TV</span><span>Jilin</span></span>');
      await document.fonts.ready;
      return true;
    })()"#)?;
    for w in [1440, 390, 320] {
        c.resize(w, 844)?;
        c.eval(
            r#"(()=>{
            const side=document.getElementById('size-test');
            side.classList.toggle('timeline-side',innerWidth>=1280);
            side.toggleAttribute('data-drawer-panels',innerWidth<1280);
            side.style.width=innerWidth>=1280?'256px':'min(100%, 320px)';
            return true;
        })()"#,
        )?;
        c.wait(
            r#"(()=>{
            const item=document.querySelector('#size-test .panel-info');
            const thumb=item.parentNode.querySelector('.panel-thumb');
            const time=item.querySelector('.panel-time');
            return thumb.offsetWidth===72 && thumb.offsetHeight===48 &&
              item.firstElementChild.offsetHeight<=20 && time.offsetHeight===16 &&
              time.lastElementChild.scrollWidth<=time.lastElementChild.clientWidth+1 &&
              item.querySelector('.panel-places').offsetHeight===16 &&
              item.parentNode.offsetHeight<=66 && item.scrollWidth<=item.clientWidth+1;
        })()"#,
        )?;
        super::chat::screenshot(&mut c, &format!("highlights-{w}"))?;
    }
    Ok(())
}

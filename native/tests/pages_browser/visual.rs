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
    let blank = RgbImage::from_pixel(TILE_W, TILE_H, image::Rgb([245; 3]));
    let mut panel = blank.clone();
    for x in 55..TILE_W {
        for y in 4..42 {
            panel.put_pixel(x, y, image::Rgb([170; 3]));
        }
    }
    assert!(overview_matches(&blank, &blank));
    assert!(!overview_matches(&blank, &panel));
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
    if updating() {
        fs::write(reference, bytes)?;
        return Ok(true);
    }
    let expected = image::open(&reference)?.into_rgb8();
    if matches(&expected, &actual) {
        return Ok(true);
    }
    let report = report_dir()?;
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

// The inventory covers many pages with live counts and dates. Compare coarse
// colour and placement across the whole viewport alongside the stricter
// per-component and full-resolution screenshot tests.
const TILE_W: u32 = 72;
const TILE_H: u32 = 48;
const COLUMNS: u32 = 10;

fn overview_matches(a: &RgbImage, b: &RgbImage) -> bool {
    if a.dimensions() != b.dimensions() {
        return false;
    }
    let mut total = 0;
    let mut changed = 0;
    for (p, q) in a.pixels().zip(b.pixels()) {
        let delta =
            p.0.iter()
                .zip(q.0)
                .map(|(x, y)| u32::from(x.abs_diff(y)))
                .sum::<u32>()
                / 3;
        total += delta;
        changed += u32::from(delta > 30);
    }
    let n = TILE_W * TILE_H;
    total <= n * 7 && changed * 100 <= n * 7
}

fn updating() -> bool {
    env::var("UPDATE_VISUAL").as_deref() == Ok("1") && env::var_os("CI").is_none()
}

fn report_dir() -> Result<PathBuf> {
    let report = env::var_os("VISUAL_REPORT")
        .map(PathBuf::from)
        .unwrap_or_else(|| env::temp_dir().join("visual-diffs"));
    fs::create_dir_all(&report)?;
    Ok(report)
}

#[derive(Default)]
pub(super) struct Overview {
    labels: Vec<String>,
    tiles: Vec<RgbImage>,
}
impl Overview {
    pub(super) fn page(&mut self, c: &mut Chrome, path: &str, width: i32) -> Result<()> {
        // The tap test scrolls auth forms down. On the feed, resizing across
        // column breakpoints preserves the reader's position while cards mount.
        // Compare the same starting point at each width.
        if matches!(path, "/login" | "/signup" | "/" | "/search") {
            c.eval(
                r#"(async()=>{
                const feed = document.querySelector('#timeline');
                const target = feed?.querySelector('#pin-994001');
                if (feed && !target) throw Error('Missing first fixture pin');
                for(let i=0;i<3;i++){
                    if(target) target.scrollIntoView({block:'start',behavior:'instant'});
                    else scrollTo({top:0,behavior:'instant'});
                    await new Promise(requestAnimationFrame);
                }
            })()"#,
            )?;
        }
        let shot = c.call(
            "Page.captureScreenshot",
            json!({"format":"jpeg","quality":80,"fromSurface":true,"optimizeForSpeed":true}),
        )?;
        let bytes = STANDARD.decode(shot["data"].as_str().ok_or("missing viewport")?)?;
        let image = image::load_from_memory(&bytes)?.into_rgb8();
        assert_eq!(image.dimensions(), (width as u32, 844), "{path}");
        self.labels.push(format!("{width} {path}"));
        self.tiles.push(image::imageops::resize(
            &image,
            TILE_W,
            TILE_H,
            FilterType::Triangle,
        ));
        Ok(())
    }
    pub(super) fn verify(&self) -> Result<()> {
        let mut sheet = RgbImage::new(
            COLUMNS * TILE_W,
            (self.tiles.len() as u32).div_ceil(COLUMNS) * TILE_H,
        );
        let xy = |i: usize| ((i as u32 % COLUMNS) * TILE_W, (i as u32 / COLUMNS) * TILE_H);
        for (i, tile) in self.tiles.iter().enumerate() {
            let (x, y) = xy(i);
            image::imageops::replace(&mut sheet, tile, x.into(), y.into());
        }
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/visual");
        let file = root.join("pages.png");
        let index = root.join("pages.txt");
        let labels = self.labels.join("\n") + "\n";
        if updating() {
            sheet.save(file)?;
            fs::write(index, labels)?;
            return Ok(());
        }
        assert_eq!(
            labels,
            fs::read_to_string(&index)?,
            "Review the new route inventory"
        );
        let mut expected = image::open(&file)?.into_rgb8();
        assert_eq!(expected.dimensions(), sheet.dimensions());
        // The Linux serif fallback wraps the mobile activities heading onto
        // another line. Compare those tiles with their reviewed Linux renders.
        if cfg!(target_os = "linux") {
            for (i, label) in self.labels.iter().enumerate() {
                let name = match label.as_str() {
                    "390 /activities" => "activities",
                    "390 /activities/new-york" => "activities-new-york",
                    _ => continue,
                };
                let tile = image::open(root.join(format!("{name}-390-linux.png")))?.into_rgb8();
                assert_eq!(tile.dimensions(), (TILE_W, TILE_H));
                let (x, y) = xy(i);
                image::imageops::replace(&mut expected, &tile, x.into(), y.into());
            }
        }
        let mut failures = Vec::new();
        for (i, tile) in self.tiles.iter().enumerate() {
            let (x, y) = xy(i);
            let before = image::imageops::crop_imm(&expected, x, y, TILE_W, TILE_H).to_image();
            if !overview_matches(&before, tile) {
                failures.push(&self.labels[i]);
            }
        }
        if !failures.is_empty() {
            let dir = report_dir()?;
            sheet.save(dir.join("pages-actual.png"))?;
            expected.save(dir.join("pages-expected.png"))?;
            fs::copy(index, dir.join("pages.txt"))?;
            return Err(format!("Page layout changes: {failures:?}").into());
        }
        Ok(())
    }
}

// Crop to the open control so an unrelated date or card cannot dominate
// the comparison. Keep real pointer, focus and keyboard states intact.
pub(super) fn panel(c: &mut Chrome, name: &str, selector: &str) -> Result<()> {
    let area=c.eval(&format!(r#"(async()=>{{
        await document.fonts.ready;
        const el=document.querySelector({selector:?});
        // A child can still be fading in after its panel has settled.
        const animations=el.getAnimations({{subtree:true}});
        await Promise.all(animations.filter(a=>a.playState==='running' &&
            Number.isFinite(a.effect.getComputedTiming().endTime)).map(a=>a.finished.catch(()=>{{}})));
        await new Promise(requestAnimationFrame);
        const r=el.getBoundingClientRect();
        return [innerWidth,document.documentElement.dataset.theme,
            Math.max(0,Math.floor(r.left)), Math.max(0,Math.floor(r.top)),
            Math.min(innerWidth,Math.ceil(r.right)), Math.min(innerHeight,Math.ceil(r.bottom))];
    }})()"#))?;
    let key = format!(
        "{name}-{}-{}",
        area[0],
        area[1].as_str().ok_or("missing theme")?
    );
    let coord = |i: usize| area[i].as_u64().unwrap_or_default() as u32;
    let (x, y, right, bottom) = (coord(2), coord(3), coord(4), coord(5));
    assert!(
        right > x + 16 && bottom > y + 16,
        "Panel outside viewport: {key} {area}"
    );
    let shot = c.call(
        "Page.captureScreenshot",
        json!({"format":"png","fromSurface":true}),
    )?;
    let png = STANDARD.decode(shot["data"].as_str().ok_or("missing screenshot")?)?;
    let frame = image::load_from_memory(&png)?.into_rgb8();
    let region = image::imageops::crop_imm(&frame, x, y, right - x, bottom - y).to_image();
    let tile = image::imageops::resize(&region, TILE_W, TILE_H, FilterType::Triangle);
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/visual/panels");
    let reference = root.join(format!("{key}.png"));
    if updating() {
        fs::create_dir_all(&root)?;
        tile.save(reference)?;
    } else if !overview_matches(&image::open(&reference)?.into_rgb8(), &tile) {
        let dir = report_dir()?;
        fs::copy(reference, dir.join(format!("{key}-expected.png")))?;
        tile.save(dir.join(format!("{key}-actual.png")))?;
        region.save(dir.join(format!("{key}-detail.png")))?;
        return Err(format!("Panel changed: {key}").into());
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires Chrome and disposable layout data"]
async fn accessible_shell() -> Result<()> {
    let server = fixture::layout().await?;
    let mut c = Chrome::launch(server.port)?;
    c.call("Page.bringToFront", json!({}))?;
    for width in [1440, 320] {
        c.resize(width, 844)?;
        c.call("Page.navigate", json!({"url":format!("{}login",c.base)}))?;
        c.wait("location.pathname==='/login' && !!document.querySelector('#login') && document.readyState==='complete'")?;
        for theme in ["light", "dark", "cream"] {
            c.eval(&format!("window.cpTheme('{theme}')"))?;
            let failures=c.eval(r#"(()=>{
                const palette=getComputedStyle(document.documentElement);
                const luminance=key=>{
                    const hex=key==='white'?'#ffffff':palette.getPropertyValue('--color-'+key).trim();
                    const rgb=hex.slice(1).match(/../g).map(s=>parseInt(s,16)/255)
                       .map(c=>c<=.04045?c/12.92:((c+.055)/1.055)**2.4);
                    return rgb[0]*.2126+rgb[1]*.7152+rgb[2]*.0722;
                };
                const failures=[];
                for(const text of ['ink','muted','subtle','link','danger','success','white']){
                    for(const surface of text==='white'?['accent','accent-hover']:['panel','page','field','raised']){
                        const [a,b]=[luminance(text),luminance(surface)].sort((x,y)=>x-y);
                        if(!((b+.05)/(a+.05)>=4.5)) failures.push([text,surface]);
                    }
                }
                return failures;
            })()"#)?;
            assert_eq!(failures, json!([]), "Insufficient contrast in {theme}");
        }
        if width == 320 {
            assert_eq!(c.eval("[...document.querySelectorAll('#login input,#login button')].filter(e=>e.offsetWidth).every(e=>e.offsetHeight>=44)")?,true);
        }
        c.call("Emulation.setEmulatedMedia",json!({"features":[{"name":"forced-colors","value":"active"},{"name":"prefers-reduced-motion","value":"reduce"}]}))?;
        c.eval("document.querySelector('.skip').focus()")?;
        assert_eq!(
            c.eval(
                r#"(()=>{
            const skip=document.activeElement, r=skip.getBoundingClientRect();
            return skip.matches('.skip') && r.top>=0 && r.bottom<=innerHeight &&
                document.elementFromPoint(r.left+r.width/2,r.top+r.height/2)===skip &&
                getComputedStyle(skip).outlineStyle==='solid' &&
                document.querySelector(skip.hash)===document.querySelector('main');
        })()"#
            )?,
            true,
            "Skip link hidden by header at {width}"
        );
        c.call("Emulation.setEmulatedMedia", json!({"features":[]}))?;
    }
    Ok(())
}

//! Exercise the actual upload markup and client, using locally generated
//! pictures and in-memory API responses. No account is contacted.
use super::*;
use std::fmt::Write as _;
#[path = "photo_roundtrip.rs"]
mod photo_roundtrip;
#[path = "../../src/pages/discussion/photos.rs"]
mod photos;

fn esc(text: &str) -> String {
    html_escape::encode_double_quoted_attribute(text).into_owned()
}
fn items<'a>(p: &'a Value, k: &str) -> &'a [Value] {
    p[k].as_array().map(Vec::as_slice).unwrap_or(&[])
}
fn field<'a>(p: &'a Value, k: &str) -> &'a str {
    p[k].as_str().unwrap_or_default()
}

fn fixture(c: &mut Chrome, width: i32, menu: bool) -> Result<()> {
    c.resize(width, 844)?;
    let mut html = String::from(
        r#"<div class="discussion"><section id="photos"><dialog class="reader-library"><div class="reader-heading"><button data-reader-close type="button">Close</button>"#,
    );
    let dishes = if menu {
        vec!["Soup & rice".into(), "<no-script>".into()]
    } else {
        vec![]
    };
    photos::picker(&mut html, 42, &dishes);
    html.push_str(r#"<div class="reader-library-grid"></div></div></dialog><article data-photo-endpoint="pins/42/photos/14">"#);
    photos::stage(
        &mut html,
        "",
        "A plate",
        &json!({"stars":4,"tags":[{"item":"Soup & rice","x":0.2,"y":0.15,"w":0.5,"h":0.7}]}),
    );
    html.push_str(r#"<strong class="reader-byline" data-total="2">Robin</strong><span class="photo-counts" data-counts='{"like":4,"wow":1}'></span></article></section><section id="reviews"><form method="post" data-request="review" action="/api/pins/42/reviews" data-method="PUT">
        <label>Your rating<input type="number" name="stars" required value="4"></label>
        <input type="file" name="photos" multiple><div class="review-attachments"><div data-attached="14"><button type="button">Remove</button></div></div>
        <button disabled>Save review</button><span role="status"></span></form></section></div>"#);
    c.eval(&format!("document.body.innerHTML={}", json!(html)))?;
    for css in [
        include_str!("../../static/chronopin.css"),
        include_str!("../../static/cards.css"),
    ] {
        c.eval(&format!(
            "document.head.appendChild(document.createElement('style')).textContent={}",
            json!(css)
        ))?;
    }
    c.eval(r#"(()=>{
        window.q=s=>document.querySelector(s);
        window.tap=s=>q(s).click();
        window.sendFiles=(selector,...names)=>{
            const dt=new DataTransfer();
            for(const name of names)dt.items.add(new File([picture],name,{type:'image/png'}));
            const input=q(selector);
            input.files=dt.files;
            input.dispatchEvent(new Event('change'));
        };
        const canvas=document.createElement('canvas');
        canvas.width=650;canvas.height=400;
        canvas.getContext('2d').fillRect(32,20,500,350);
        q('article img').src=canvas.toDataURL();
        const second=q('article').cloneNode(true);
        second.dataset.photoEndpoint='pins/42/photos/15';
        q('article').after(second);
        window.sent=[];
        window.results=[];
        window.fetch=async (url,options={})=>{
            if(!options.method||options.method==='GET')return new Response('{}');
            const data=options.body;
            sent.push({method:options.method,caption:data.get('caption'),name:data.get('file')?.name,ids:data.getAll('uploadId'),
                stars:data.get('stars'),tags:JSON.parse(data.get('tags')),removed:JSON.parse(data.get('removePhotoIds')),
                review:data.getAll('photos').map(photo=>photo.name)});
            return new Response('{}',{status:results.shift()||503});
        };
        return new Promise(resolve=>canvas.toBlob(blob=>{window.picture=blob;resolve(true)}));
    })()"#)?;
    c.eval(concat!(
        include_str!("../../static/cards.js"),
        "\n;",
        include_str!("../../static/forms.js"),
        "\n;",
        include_str!("../../static/photo-tags.js")
    ))?;
    Ok(())
}
fn drag(c: &mut Chrome, touch: bool) -> Result<()> {
    let box_ = c.eval(
        r#"(()=>{
        const img=q('.reader-library .photo-stage img');
        img.scrollIntoView({block:'center',behavior:'instant'});
        const b=img.getBoundingClientRect();return [b.left,b.top,b.width,b.height];
    })()"#,
    )?;
    // TouchEnd has no active points. Send the final coordinates on TouchMove.
    for (step, (x, y)) in [(0.85, 0.75), (0.25, 0.15), (0.25, 0.15)]
        .into_iter()
        .enumerate()
    {
        let x = box_[0].as_f64().unwrap() + box_[2].as_f64().unwrap() * x;
        let y = box_[1].as_f64().unwrap() + box_[3].as_f64().unwrap() * y;
        if touch {
            let points = if step == 2 {
                json!([])
            } else {
                json!([{"x":x,"y":y,"id":1}])
            };
            c.call(
                "Input.dispatchTouchEvent",
                json!({"type":(["touchStart","touchMove","touchEnd"][step]),"touchPoints":points}),
            )?;
        } else {
            c.call("Input.dispatchMouseEvent",json!({"type":(["mousePressed","mouseMoved","mouseReleased"][step]),"button":"left","buttons":if step==2{0}else{1},"clickCount":1,"x":x,"y":y}))?;
        }
    }
    c.wait("!q('.photo-tag-actions').hidden")?;
    Ok(())
}

#[test]
#[ignore = "requires Chrome"]
fn region_editor_and_gallery() -> Result<()> {
    for width in [1440, 390] {
        let mut c = Chrome::launch(0)?;
        fixture(&mut c, width, true)?;
        if width == 390 {
            c.call(
                "Emulation.setTouchEmulationEnabled",
                json!({"enabled":true,"maxTouchPoints":1}),
            )?;
        }
        c.eval("tap('.reader-grid button')")?;
        c.wait("q('.reader-library').open && q('.reader-badge').textContent.includes('5')")?;
        c.eval("tap('.reader-library-grid button')")?;
        c.wait("q('.reader-byline').textContent==='2 photos by Robin'")?;
        c.wait("q('.reader-viewer').open && q('.reader-viewer img').naturalWidth===650")?;
        c.eval("tap('.reader-nav [aria-label=\"Next photo\"]')")?;
        c.wait("q('.reader-position').textContent.includes('2/2') && q('.reader-nav').closest('article').dataset.photoEndpoint.endsWith('/15')")?;
        c.eval("tap('.reader-nav [aria-label=\"Previous photo\"]')")?;
        c.wait("q('.reader-position').textContent.includes('1/2') && q('.reader-nav').closest('.reader-image') != null")?;
        assert_eq!(c.eval(r#"(()=>{
          const tag=q('.reader-viewer .photo-tag'), b=tag.getBoundingClientRect(), i=q('.reader-viewer img').getBoundingClientRect();
          return Math.abs((b.left-i.left)/i.width-.2)<.001 && Math.abs(b.width/i.width-.5)<.001 &&
            Math.abs((b.top-i.top)/i.height-.15)<.001 && Math.abs(b.height/i.height-.7)<.001 &&
            q('.photo-dishes').textContent.includes('Soup & rice');
        })()"#)?,true);
        c.eval("q('.reader-viewer').close();tap('.reader-show');sendFiles('#reader-files','plate.png')")?;
        c.wait(
            "q('.reader-library').open && q('.reader-library .photo-stage img').naturalWidth===650",
        )?;
        drag(&mut c, width == 390)?;
        c.eval("window.choose=()=>{const s=q('.photo-tag-actions select');s.selectedIndex=1;s.dispatchEvent(new Event('change'));tap('[data-tag-add]')};choose()")?;
        c.wait("q('.photo-regions .photo-tag span')?.textContent==='Soup & rice'")?;
        c.eval(r#"tap('.photo-tag-list button');window.key=(key,shiftKey=false)=>q('.reader-library .photo-stage').dispatchEvent(new KeyboardEvent('keydown',{key,shiftKey,cancelable:true,bubbles:true}));key('ArrowRight');key('ArrowDown',true);key('Enter')"#)?;
        c.wait("document.activeElement===q('.photo-tag-actions select')")?;
        c.eval("tap('[data-tag-cancel]')")?;
        assert_eq!(
            c.eval("q('.photo-draft').hidden && q('.photo-tag-actions').hidden")?,
            true
        );
        drag(&mut c, width == 390)?;
        c.eval("choose();tap('.reader-library .photo-stars button:nth-child(4)');q('input[name=caption]').value='A plate';tap('.photo-submit button')")?;
        c.wait("sent.length===1 && !q('.reader-library fieldset').disabled")?;
        let saved = c.eval("sent[0]")?;
        assert_eq!(saved["name"], "plate.png");
        assert_eq!(saved["caption"], "A plate");
        assert_eq!(saved["stars"], "4");
        assert_eq!(saved["tags"][0]["item"], "Soup & rice");
        for (key, want) in [("x", 0.25), ("y", 0.15), ("w", 0.6), ("h", 0.6)] {
            assert!(
                (saved["tags"][0][key].as_f64().unwrap() - want).abs() < 0.02,
                "{key}: {saved}"
            );
        }
        assert_eq!(c.eval("q('.reader-library').scrollWidth<=q('.reader-library').clientWidth+1 && q('.photo-tag-list').children.length===1")?,true);
        c.eval("results.push(201);tap('.photo-submit button')")?;
        c.wait("!q('.reader-library').open && sent.length===2")?;
        assert_eq!(saved, c.eval("sent[1]")?);
        assert!(c.errors.is_empty(), "{:?}", c.errors);
    }
    Ok(())
}

#[test]
#[ignore = "requires Chrome"]
fn multi_upload_and_review_attachments() -> Result<()> {
    let mut c = Chrome::launch(0)?;
    fixture(&mut c, 390, false)?;
    c.eval("tap('.reader-show');sendFiles('#reader-files','first.png','second.png');results.push(201,503);tap('.photo-submit button')")?;
    c.wait("sent.length===2 && !q('.reader-library fieldset').disabled && q('.photo-choices').children.length===1")?;
    c.eval("results.push(201);tap('.photo-submit button')")?;
    c.wait("sent.length===3 && !q('.reader-library').open")?;
    assert_eq!(c.eval("sent[0].ids[0].length===32 && sent[0].ids[0]!==sent[1].ids[0] && sent[1].ids[0]===sent[2].ids[0]")?,true);
    assert_eq!(
        c.eval("sent.map(s=>s.name)")?,
        json!(["first.png", "second.png", "second.png"])
    );
    c.eval("tap('[data-attached] button');sendFiles('#reviews input[type=file]','pears.png','plums.png');tap('.review-attachments div:nth-child(2) button');q('#reviews form').requestSubmit()")?;
    c.wait("sent.length===4")?;
    assert_eq!(c.eval("sent[3].review")?, json!(["plums.png"]));
    assert_eq!(c.eval("sent[3].removed")?, json!([14]));
    assert_eq!(c.eval("sent[3].method")?, "PUT");
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    Ok(())
}

#[test]
#[ignore = "requires Chrome"]
fn item_review_dialog() -> Result<()> {
    for width in [390, 1440] {
        let mut c = Chrome::launch(0)?;
        fixture(&mut c, width, true)?;
        let mut dialog = String::from(
            r#"<template data-rating-summary='{"Soup &amp; rice":{"average":3,"count":2}}'></template>
            <section id="restaurant-menu"><div><button data-rate-dish="Soup &amp; rice">Soup &amp; rice <span>☆</span></button>
            <template data-dish-photo><figure><img alt="Soup"><figcaption>Photo one</figcaption></figure></template>
            <template data-dish-photo><figure><img alt="Rice"><figcaption>Photo two</figcaption></figure></template>
            <details><small><span data-estimate="4.5">☆ ≈ 4.5/5</span>Source review</small></details></div><div><button data-rate-dish="Pasta">Pasta <span>☆</span></button></div></section>"#,
        );
        photos::review_dialog(&mut dialog, 42, "/images/user-photo-", None);
        c.eval(&format!(
            "q('.discussion').insertAdjacentHTML('beforeend',{})",
            json!(dialog)
        ))?;
        c.eval(r#"(()=>{
            window.calls=[];
            window.currentReview=null;
            window.fetch=async(url,opts)=>{
                const method=opts.method||'GET';
                calls.push([method,url]);
                if(method==='PUT'){
                    currentReview={mine:true,userName:'Alex',stars:Number(opts.body.get('stars')),comment:opts.body.get('comment'),photos:[{id:17,blobName:'user-photo-9.png'}]};
                    return new Response('{}');
                }
                if(method==='DELETE'){currentReview=null;return new Response(null,{status:204})}
                return new Response(JSON.stringify({summary:{count:currentReview?1:0,average:currentReview?.stars},reviews:currentReview?[currentReview]:[]}));
            };
        })()"#)?;
        c.eval(include_str!("../../static/dish-reviews.js"))?;
        assert_eq!(c.eval("calls.length")?, 0);
        assert_eq!(
            c.eval("q('[data-rate-dish] span').textContent")?,
            "★ ≈ 3.5/5"
        );
        c.eval("tap('[data-rate-dish] .dish-thumb')")?;
        c.wait("q('#dish-reviews').open && !!q('#dish-reviews [role=radio]')")?;
        assert_eq!(
            c.eval("calls[0][1]")?,
            "/api/pins/42/reviews?item=Soup%20%26%20rice"
        );
        c.wait("q('[data-external-reviews]').textContent.includes('Source review')")?;
        c.eval("tap('[data-slide=\"1\"]')")?;
        c.wait("q('.dish-image-controls span').textContent==='2 / 2'")?;
        c.eval("tap('#dish-reviews [type=submit]')")?;
        assert_eq!(c.eval("calls.length")?, 1);
        c.eval("tap('#dish-reviews [role=radio]:nth-child(3)');q('#dish-reviews textarea').value='<dish>';tap('#dish-reviews [type=submit]')")?;
        c.wait("q('#dish-reviews [data-attached]')?.dataset.attached==='17' && q('#dish-reviews article p').textContent==='<dish>'")?;
        assert_eq!(c.eval("q('#dish-reviews').clientWidth>=q('#dish-reviews').scrollWidth-1 && !q('#dish-reviews dish')")?,true);
        c.eval("tap('#dish-reviews [data-remove-review]')")?;
        c.wait("q('#dish-reviews [data-remove-review]')?.hidden && !q('#dish-reviews article')")?;
        c.eval("tap('#dish-reviews [data-step=\"1\"]')")?;
        c.wait("q('#dish-review-name').textContent==='Pasta' && !!q('#dish-reviews form')")?;
        assert_eq!(
            c.eval("calls.map(a=>a[0])")?,
            json!(["GET", "PUT", "GET", "DELETE", "GET", "GET"])
        );
        assert_eq!(
            c.eval("calls.at(-1)[1]")?,
            "/api/pins/42/reviews?item=Pasta"
        );
        c.eval("tap('#dish-reviews [data-close-dish]')")?;
        c.wait("!q('#dish-reviews').open")?;
        assert!(c.errors.is_empty(), "{:?}", c.errors);
    }
    Ok(())
}

#[test]
#[ignore = "requires Chrome"]
fn camera_preview_in_listings_and_photo_error_messages() -> Result<()> {
    let photo = heic_rs::Image::zeroed(32, 64, heic_rs::PixelLayout::Rgb8, 2048).unwrap();
    let bytes = heic_rs::encode(&photo, &heic_rs::EncodeOptions::lossless()).unwrap();
    for width in [390, 1440] {
        let mut c = Chrome::launch(0)?;
        fixture(&mut c, width, true)?;
        c.eval(&format!(
            "window.cameraBytes=new Uint8Array({})",
            json!(bytes)
        ))?;
        c.eval(r#"(()=>{
          const form=document.createElement('form');
          form.innerHTML='<label><input data-files type=file></label><small data-file-info></small><div class=listing-picture></div>';
          document.body.append(form);
          configureListingMedia(form,form);
          const api=window.fetch;
          window.previewCalls=[];
          window.fetch=async(url,opts)=>{
            if(url!=='/api/media/photo-preview')return api(url,opts);
            previewCalls.push(opts.body.get('file').name);
            const cv=document.createElement('canvas');
            cv.width=32;cv.height=64;
            return new Response(await new Promise(done=>cv.toBlob(done,'image/jpeg')));
          };
          const dt=new DataTransfer();
          dt.items.add(new File([cameraBytes],'listing.HEIC',{type:'application/octet-stream'}));
          q('[data-files]').closest('label').dispatchEvent(new DragEvent('drop',{dataTransfer:dt}));
        })()"#)?;
        c.wait("q('.listing-picture img')?.naturalHeight===64")?;
        assert_eq!(c.eval("previewCalls")?, json!(["listing.HEIC"]));
        c.eval("sendFiles('[data-files]','cover.png')")?;
        c.wait("q('.listing-picture img')?.naturalWidth===650")?;
        assert_eq!(c.eval("previewCalls.length")?, 1);
        c.eval("tap('.reader-show');sendFiles('#reader-files','plate.png');results.push(503,413,429);tap('.photo-submit button')")?;
        c.wait("q('.photo-status').textContent.includes('Please try again.')")?;
        c.eval("tap('.photo-submit button')")?;
        c.wait("q('.photo-status').textContent.includes('40 MP')")?;
        c.eval("tap('.photo-submit button')")?;
        c.wait("q('.photo-status').textContent.includes('tomorrow')")?;
        assert!(c.errors.is_empty(), "{:?}", c.errors);
    }
    Ok(())
}

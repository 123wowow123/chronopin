//! Offline browser fixtures. No provider is contacted and the media doubles
//! never play a sound. CDP drives the browser's real range controls.
use super::*;

fn key(c: &mut Chrome, key: &str, code: u8) -> Result<()> {
    for kind in ["keyDown", "keyUp"] {
        c.call(
            "Input.dispatchKeyEvent",
            json!({"type":kind, "key":key, "code":key,"windowsVirtualKeyCode":code}),
        )?;
    }
    Ok(())
}

fn fixture() -> Result<Chrome> {
    let mut c = Chrome::launch(0)?;
    c.eval(
        r#"(()=>{
      document.documentElement.lang='en';
      window.q=s=>document.querySelector(s);
      window.tap=s=>q(s).click();
      window.cpLabel=k=>k;
      window.pagePath=k=>k;
      // Never set a real iframe source, even with Chrome's network block.
      Object.defineProperty(HTMLIFrameElement.prototype,'src',{
        set(url){this.dataset.requested=url},get(){return this.dataset.requested}
      });
    })()"#,
    )?;
    for css in [
        include_str!("../../static/catalog.css"),
        include_str!("../../static/cards.css"),
        include_str!("../../static/pin-article.css"),
    ] {
        c.eval(&format!(
            "document.head.appendChild(document.createElement('style')).textContent={}",
            json!(css)
        ))?;
    }
    Ok(c)
}

#[test]
#[ignore = "requires Chrome"]
fn localized_claim_dates_keep_the_calendar_day() -> Result<()> {
    let mut c = fixture()?;
    c.eval(r##"(()=>{
      document.documentElement.lang='fr';
      document.body.innerHTML=`<main data-pin-page><dl class="date-ranges">
        <dd data-claim-days="2026-01-09 2026-01-11" title="Jan 9, 2026 (source)&#10;Jan 11, 2026 (example)">
          <time datetime="2026-01-09">Jan 9, 2026</time>
          <span data-day-range="2026-01-09 2026-01-11" data-day-label="possible {range}">Jan 9 – 11, 2026</span>
        </dd></dl></main>`;
    })()"##)?;
    c.eval(include_str!("../../static/pin-detail.js"))?;
    assert_eq!(
        c.eval(r#"(()=>{
          const date=new Intl.DateTimeFormat('fr',{month:'short',day:'numeric',year:'numeric',timeZone:'UTC'});
          const start=new Date('2026-01-09T00:00:00Z'), end=new Date('2026-01-11T00:00:00Z');
          return q('time').textContent===date.format(start) &&
            q('dd').title.includes(date.format(end)+' (example)') &&
            q('[data-day-range]').textContent.startsWith('possible 9') &&
            q('[data-day-range]').textContent.includes('11');
        })()"#)?,
        true
    );
    Ok(())
}

#[test]
#[ignore = "requires Chrome"]
fn detail_date_preserves_scores_in_a_single_row() -> Result<()> {
    let mut c = fixture()?;
    c.eval(
        r##"(()=>{
      document.body.innerHTML = `<main data-pin-page><article class="pin-story">
        <div class="card-date">
          <a href="#"><time>01/06/2027 - 01/09/2027</time></a>
          <a class="card-badge" href="#">Scheduled</a>
          <a class="card-badge" href="#">92%<span> confidence</span></a>
          <span class="card-badge impact">5</span>
        </div></article></main>`;
    })()"##,
    )?;
    for width in [320, 390, 720] {
        c.resize(width, 844)?;
        assert_eq!(
            c.eval(
                r#"(()=>{
              const row=q('.card-date'), score=row.children[2], range=document.createRange();
              range.selectNodeContents(score.firstChild);
              return row.scrollWidth<=row.clientWidth && row.offsetHeight<=22 &&
                range.getBoundingClientRect().right<=score.getBoundingClientRect().right &&
                row.lastElementChild.offsetWidth>0;
            })()"#
            )?,
            true,
            "Date or score overflow at {width}px"
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires Chrome"]
fn playback() -> Result<()> {
    let mut c = fixture()?;
    c.resize(390, 844)?;
    c.eval(r##"(()=>{
      const song=name=>`<article><figure class="catalog-gallery"><div class="catalog-track"><a href="#"></a></div></figure>
        <div class="song-actions" data-song="${name}" data-artist="Test">
        <button hidden data-preview>Preview</button><audio controls preload="none"></audio>
        <a class="song-full" href="#" data-clip="abcdefghijk">Full song</a></div></article>`;
      document.body.innerHTML='<div class="catalog">'+song('One')+song('One')+song('Two')+'</div>';
      window.tracks=[...document.querySelectorAll('audio')];
      for(const audio of tracks){
        Object.defineProperties(audio,{
          src:{value:audio.closest('.song-actions').dataset.song},
          duration:{value:30},currentTime:{value:0,writable:true},
          paused:{value:true,writable:true},ended:{value:false,writable:true}
        });
        audio.play=async()=>{if(audio.fail)throw Error();audio.paused=false;audio.ended=false;audio.dispatchEvent(new Event('play'))};
        audio.pause=()=>{audio.paused=true;audio.dispatchEvent(new Event('pause'))};
        audio.finish=()=>{audio.paused=audio.ended=true;audio.dispatchEvent(new Event('ended'))};
      }
    })()"##)?;
    c.eval(include_str!("../../static/catalog.js"))?;
    c.eval("tap('[data-preview]')")?;
    c.wait("!tracks[0].paused && q('[data-play]').ariaLabel==='Pause' && q('[data-locate]').textContent==='One'")?;
    for width in [390, 1280] {
        c.resize(width, 844)?;
        c.wait("[...q('.music-dock').querySelectorAll('input,button')].every(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.left>=0&&r.right<=innerWidth&&r.bottom<=innerHeight})")?;
    }
    c.eval("q('[data-seek]').focus()")?;
    key(&mut c, "ArrowRight", 39)?;
    c.wait("tracks[0].currentTime===0.1")?;
    c.eval("q('[data-volume]').focus()")?;
    key(&mut c, "ArrowLeft", 37)?;
    c.wait("tracks[0].volume===0.84")?;
    c.eval("tap('[data-mute]')")?;
    c.wait("tracks[0].muted && q('[data-volume]').value==='0'")?;
    c.eval("tap('[data-mute]');tap('[data-play]')")?;
    c.wait("!tracks[0].muted && q('[data-volume]').value==='84' && tracks[0].paused")?;
    c.eval("tap('[data-next]')")?;
    c.wait("tracks[0].paused && !tracks[2].paused && tracks[2].volume===0.84")?;
    c.eval("tap('[data-prev]');tap('[data-continue]');tracks[0].finish()")?;
    c.wait("tracks.every(a=>a.paused) && q('[data-continue]').ariaPressed==='false'")?;
    c.eval("tap('[data-continue]');tap('[data-play]');tracks[0].finish()")?;
    c.wait("!tracks[2].paused")?;
    c.eval("tracks[0].fail=true;tap('[data-preview]')")?;
    c.wait("tracks.every(a=>a.paused) && q('.music-title [role=status]').textContent.includes('retry')")?;
    c.eval("tracks[0].fail=false;tap('[data-play]')")?;
    c.wait("!tracks[0].paused")?;
    c.eval("tap('.song-full')")?;
    c.wait("tracks[0].paused && q('.music-dock').hidden && q('.catalog-player iframe').src.includes('abcdefghijk') && q('.catalog-track').inert")?;
    c.eval("q('.catalog-player iframe').dispatchEvent(new Event('error'));tap('.catalog-retry')")?;
    c.wait("!!q('.catalog-player iframe')")?;
    key(&mut c, "Escape", 27)?;
    c.wait("!q('.catalog-player') && !q('.catalog-track').inert && document.activeElement===q('.song-full')")?;
    c.eval("tap('[data-preview]');tap('[data-dismiss]')")?;
    c.wait("tracks.every(a=>a.paused) && q('.music-dock').hidden && document.activeElement===q('[data-preview]')")?;
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    Ok(())
}

#[test]
#[ignore = "requires Chrome"]
fn youtube_pins_keep_a_linked_poster_even_with_playback_enabled() -> Result<()> {
    let mut c = fixture()?;
    c.eval(r##"(()=>{
        document.body.dataset.videoDesktop='';
        document.body.dataset.videoMobile='';
        const media='<div class="card-media"><a class="card-photo" data-video="YouTube" data-video-id="abcdefghijk" href="https://www.youtube.com/watch?v=abcdefghijk" target="_blank"><img alt="Preview" src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw=="></a></div>';
        document.body.innerHTML='<main id="content" data-pin-page><article class="pin-story">'+media+'</article><article class="pin-card">'+media+'</article></main>';
    })()"##)?;
    c.wait("[...document.images].every(img=>img.complete && img.naturalWidth>0)")?;
    c.eval(&format!(
        "((location)=>{{\n{}\n}})({{search:'?play=1'}})",
        include_str!("../../static/cards.js")
    ))?;
    for width in [390, 1440] {
        c.resize(width, 844)?;
        assert_eq!(c.eval(r#"new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>{
          let external=0;
          const guard=e=>{if(!e.defaultPrevented)external++;e.preventDefault()};
          window.addEventListener('click',guard);
          for(const a of document.querySelectorAll('.card-photo')) a.click();
          window.removeEventListener('click',guard);
          resolve(external===2 && [...document.querySelectorAll('.card-media')].every(f=>!f.shadowRoot && f.querySelector('img')));
        })))"#)?,true);
    }
    Ok(())
}

#[test]
#[ignore = "requires Chrome"]
fn story_video_plays_only_on_request() -> Result<()> {
    for (query, expected) in [("?play=0", 0), ("?play=1", 1), ("?autoplay=1", 1)] {
        let mut c = fixture()?;
        c.resize(390, 844)?;
        c.eval(r##"(()=>{
            const video = '<div class="card-media" style="--media-ratio:1.6"><a href="#" class="card-photo" data-video="Vimeo" data-video-id="12345678">Play</a></div>';
            document.body.innerHTML = '<main id="content" data-pin-page><article class="pin-story">'+video+
              '</article><div data-related><div class="results-grid"></div></div></main>';
            window.frame = q('.card-media');
            frame.dataset.mediaCarousel = 'true';
            frame.insertAdjacentHTML('beforeend','<a href="#" class="card-photo" hidden>Photo</a><div class="card-dots"><button type="button" data-slide="0" aria-label="Video 1 of 2" aria-pressed="true"></button><button type="button" data-slide="1" aria-label="Image 2 of 2" aria-pressed="false"></button></div>');
            window.player = () => frame.shadowRoot?.querySelector('iframe');
            window.related = '<article class="pin-card">'+video+'</article>';
        })()"##)?;
        // Host the script on about:blank with only the query supplied by this fixture.
        c.eval(&format!(
            "((location)=>{{\n{}\n}})({{search:{query:?}}})",
            include_str!("../../static/cards.js")
        ))?;
        c.wait(&format!("player()?.src.includes('autoplay={expected}')"))?;
        assert_ne!(c.eval("document.activeElement===frame")?, true);
        c.wait("q('.card-dots').offsetWidth>0 && q('.card-dots').getBoundingClientRect().top >= player().getBoundingClientRect().bottom")?;
        c.eval("tap('[data-slide=\"1\"]')")?;
        c.wait("!player() && q('.card-photo:not([hidden])').textContent==='Photo' && q('.card-dots').offsetWidth>0")?;
        c.eval("tap('[data-slide=\"0\"]')")?;
        c.wait("player()?.src.includes('autoplay=0')")?;
        c.eval("q('.results-grid').innerHTML=related;window.dispatchEvent(new Event('pagehide'));window.dispatchEvent(new Event('pageshow'))")?;
        c.wait("player()?.src.includes('autoplay=0')")?;
        c.eval("new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true))))")?;
        assert_eq!(
            c.eval("!!q('.pin-card .card-media').shadowRoot?.querySelector('iframe')")?,
            false,
            "Related cards must still follow the mobile video preference"
        );
        assert!(c.errors.is_empty(), "{:?}", c.errors);
    }
    Ok(())
}

#[test]
#[ignore = "requires Chrome"]
fn video_breakpoints() -> Result<()> {
    let mut c = fixture()?;
    c.resize(639, 800)?;
    c.eval(r##"(()=>{
      document.body.dataset.videoDesktop='';
      document.body.innerHTML=`<main id="timeline"><article class="pin-card">
       <div class="card-media" data-media-carousel style="--media-ratio:1.6">
        <a href="#" class="card-photo" data-video="Vimeo" data-video-id="12345678">Play</a>
        <a href="#" class="card-photo" hidden>Next</a>
        <div class="card-dots"><button data-slide="0" aria-pressed="true"></button><button data-slide="1"></button></div>
       </div></article></main>`;
      window.frame=q('.card-media');
      window.shadow=s=>frame.shadowRoot?.querySelector(s);
    })()"##)?;
    c.eval(include_str!("../../static/cards.js"))?;
    c.eval(
        "new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true))))",
    )?;
    assert_eq!(c.eval("!!shadow('iframe')")?, false);
    c.resize(640, 800)?;
    c.wait(
        "shadow('iframe')?.src.includes('autoplay=0') && shadow('iframe').src.includes('vimeo.com/video/12345678')",
    )?;
    c.resize(390, 800)?;
    c.wait("!shadow('iframe')")?;
    c.eval("tap('.card-photo')")?;
    c.wait("shadow('iframe')?.src.includes('autoplay=1')")?;
    c.eval(
        "shadow('iframe').dispatchEvent(new Event('error'));shadow('[part=video-failed]').click()",
    )?;
    c.wait("!!shadow('iframe')")?;
    c.eval("shadow('[aria-label=Next]').click()")?;
    c.wait("!shadow('iframe') && q('[data-slide]:last-child').ariaPressed==='true'")?;
    c.eval("tap('[data-slide]:first-child');tap('.card-photo')")?;
    key(&mut c, "Escape", 27)?;
    c.wait("!shadow('iframe') && document.activeElement===q('.card-photo')")?;
    c.eval("document.body.dataset.videoMobile='';delete document.body.dataset.videoDesktop; q('.pin-card').replaceWith(q('.pin-card').cloneNode(true));window.frame=q('.card-media');true")?;
    c.wait("shadow('iframe')?.src.includes('autoplay=0')")?;
    c.resize(1200, 800)?;
    c.wait("!shadow('iframe')")?;
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    Ok(())
}

#[test]
#[ignore = "requires Chrome"]
fn video_model_cost_uses_per_second_price() -> Result<()> {
    let mut c = fixture()?;
    c.resize(390, 844)?;
    c.eval(r#"(()=>{
      document.body.innerHTML=`
        <details class="model-other"><summary>Other comparisons</summary>
        <section class="model-plot" data-model-pin="24" data-models="[]">
        <select></select><select></select><input type="checkbox" checked><button hidden>Retry</button>
        <div data-graph></div><output></output></section></details>`;
      window.fetch=async path=>path.endsWith('/model-chart')?Response.json({
        kind:'video',pinned:'video',pinnedYear:2026,years:[2026],publishedOn:'2026-12-28',
        points:[{name:'Video',key:'video',pinId:24,elo:1300,price:0.34,year:2026}]
      }):new Response(null,{status:503});
    })()"#)?;
    c.eval(include_str!("../../static/series.js"))?;
    c.wait("q('.model-cost output')?.textContent.includes('$0.34/s') && q('.model-cost [data-pinned]')?.getClientRects().length && !q('.model-other').open")?;
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    Ok(())
}

#[test]
#[ignore = "requires Chrome"]
fn chart_controls() -> Result<()> {
    let mut c = fixture()?;
    c.eval(r#"(()=>{
      document.body.innerHTML=`
        <section data-earnings="24" hidden></section>
        <section class="insight" data-series="24"><button>Load</button><span role="status"></span></section>
        <details class="model-other"><summary>Other comparisons</summary>
        <section class="model-plot" data-model-pin="24" data-models="[]">
        <select></select><select></select><input type="checkbox" checked><button hidden>Retry</button>
        <div data-graph></div><output></output></section></details>`;
      window.fetch=async(path)=>{
        if (path.endsWith('/earnings-trends'))return Response.json({trends:{symbol:'AAA',eps:[
          {label:'Jan',end:'2025-01',actual:2,estimate:1.9},{label:'Feb',end:'2025-02',estimate:1}],
          quarterly:[{label:'Q1',revenue:100,earnings:25},{label:'Q2',revenue:20,earnings:-5}],
          annual:[{label:'2025',revenue:150,earnings:30}]}});
        if (path.endsWith('/series'))return Response.json([{label:'Cost',marked:'2024-01-01',points:[
          {day:'2025-01-01',value:90},{day:'2024-01-01',value:60}]}]);
        if (path.endsWith('/model-chart'))return Response.json({
          pinned:null,pinnedYear:2025,years:[2025],publishedOn:'2026-12-28',
          unscored:{name:'Pending model',price:2,year:2025},points:[
          {name:'Scored model',key:'a',elo:1300,price:1,year:2025}]});
        if (path.endsWith('/time-horizon'))return Response.json({pinned:'b',points:[
          {date:'2024-01-01',name:'First',key:'a',p80:{minutes:1},thread:true},
          {date:'2025-01-02',name:'Second',key:'b',p80:{minutes:2},p50:{minutes:3}}]});
        return new Response(null,{status:503});
      };
      window.chartButton=label=>[...document.querySelectorAll('.model-plot button')].find(b=>b.textContent===label);
    })()"#)?;
    c.eval(include_str!("../../static/series.js"))?;
    c.wait("q('[data-earnings] output')?.textContent.includes('Beat') && q('[data-earnings]>div:last-of-type output').textContent.includes('-25.00%')")?;
    c.eval("q('[data-earnings] g').focus()")?;
    key(&mut c, "ArrowRight", 39)?;
    c.wait("q('[data-earnings] output').textContent.includes('Upcoming')")?;
    c.eval("tap('[data-earnings] button')")?;
    c.wait("q('[data-earnings] button').ariaPressed==='true' && q('[data-earnings]>div:last-of-type output').textContent.includes('20.00%')")?;
    c.eval("tap('[data-earnings] button:last-child');tap('[data-series] button')")?;
    c.wait("q('[data-earnings] button').ariaPressed==='false' && q('[data-series] input')?.value==='0'")?;
    c.eval("q('[data-series] input').focus()")?;
    key(&mut c, "ArrowRight", 39)?;
    c.wait("q('[data-series] output').textContent.includes('90')")?;
    c.wait("q('.model-cost output')?.textContent.includes('Not rated yet') && !q('.model-cost [data-pinned]') && !!q('.model-cost [data-point]')")?;
    c.eval("q('.model-other').open=true")?;
    c.eval("const m=q('.model-plot select');m.value=[...m.options].find(o=>o.text.includes('Epoch')).value;m.onchange()")?;
    c.wait("q('.model-plot output').textContent.includes('unavailable') && !q('.model-plot button').hidden")?;
    c.eval("m.value=[...m.options].find(o=>o.text.includes('80%')).value;m.onchange()")?;
    c.wait("chartButton('2025+').ariaPressed==='true' && document.querySelectorAll('[data-graph] circle').length===1")?;
    c.eval("chartButton('2025+').click();chartButton('Thread names').click()")?;
    c.wait("q('[data-thread-label]')?.textContent==='First'")?;
    c.eval("chartButton('50%').click();tap('.model-plot input');tap('.model-plot [aria-haspopup=dialog]')")?;
    c.wait("!!q('dialog[open]') && !q('.model-plot input').checked && chartButton('50%').ariaPressed==='true' && document.querySelectorAll('[data-graph] circle').length===1")?;
    key(&mut c, "Escape", 27)?;
    c.wait("!q('dialog[open]') && !q('.model-plot input').checked")?;
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    Ok(())
}

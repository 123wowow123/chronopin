//! Loopback-only Messenger interactions. Real navigation and session storage
//! require an origin. The page supplies its own fake, in-memory message API.
use super::*;
use axum::{Router, response::Html, routing::get};

async fn fixture(width: i32, touch: bool) -> Result<Chrome> {
    let style = concat!(
        include_str!("../../static/theme.css"),
        include_str!("../../static/chronopin.css"),
        include_str!("../../static/timeline.css"),
        include_str!("../../static/navigation.css"),
        include_str!("../../static/notices.css"),
        include_str!("../../static/chat.css"),
        include_str!("../../static/panels.css")
    );
    let mut page =
        include_str!("chat.html").replace("<body>", &format!("<style>{style}</style><body>"));
    for (path, body) in [
        ("chat-mock.js", include_str!("chat-mock.js")),
        (
            "../../static/chat-preview.js",
            include_str!("../../static/chat-preview.js"),
        ),
        ("../../static/chat.js", include_str!("../../static/chat.js")),
    ] {
        page = page.replace(
            &format!(r#"<script src="{path}"></script>"#),
            &format!(
                "<script>{}</script>",
                body.replace("</script>", r"<\/script>")
            ),
        );
    }
    let app = Router::new()
        .route("/", get(Html(page.clone())))
        .route("/messages", get(Html(page)));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut c = Chrome::launch(port)?;
    c.call("Page.bringToFront", json!({}))?;
    c.call(
        "Emulation.setFocusEmulationEnabled",
        json!({"enabled":true}),
    )?;
    c.call(
        "Emulation.setTouchEmulationEnabled",
        json!({"enabled":touch}),
    )?;
    if touch {
        phone_size(&mut c, width, 844)?;
    } else {
        c.resize(width, 844)?;
    }
    c.wait("document.readyState==='complete' && !!window.mock && !!window.cpChatUI")?;
    assert_eq!(c.status, Some(200));
    Ok(c)
}

fn phone_size(c: &mut Chrome, width: i32, height: i32) -> Result<()> {
    c.call(
        "Emulation.setDeviceMetricsOverride",
        json!({"width":width,"height":height,"deviceScaleFactor":1,"mobile":true}),
    )?;
    Ok(())
}

fn visit(c: &mut Chrome, path: &str) -> Result<()> {
    let url = format!("{}{path}", c.base);
    c.call("Page.navigate", json!({"url":url}))?;
    c.wait(&format!("location.href==={url:?} && document.readyState==='complete' && !!window.mock && !!window.cpChatUI"))
}

// Use actual mouse and touch gestures so clipping, stacking and pointer-event
// mistakes cannot silently pass through HTMLElement.click().
fn hit_point(c: &mut Chrome, selector: &str) -> Result<Value> {
    let point = c.eval(&format!(
        r#"(()=>{{
      const target=document.querySelector({selector:?});
      if(!target||target.disabled||!target.getClientRects().length)return null;
      const r=target.getBoundingClientRect(),x=r.x+r.width/2,y=r.y+r.height/2;
      return target.contains(document.elementFromPoint(x,y))?[x,y]:null;
    }})()"#
    ))?;
    if !point.is_array() {
        return Err(format!("Missing or covered chat control {selector}").into());
    }
    Ok(point)
}
pub(super) fn press(c: &mut Chrome, selector: &str, touch: bool) -> Result<()> {
    let point = hit_point(c, selector)?;
    if touch {
        c.call(
            "Input.dispatchTouchEvent",
            json!({"type":"touchStart","touchPoints":[{"x":point[0],"y":point[1],"id":1}]}),
        )?;
        c.call(
            "Input.dispatchTouchEvent",
            json!({"type":"touchEnd","touchPoints":[]}),
        )?;
    } else {
        for kind in ["mouseMoved", "mousePressed", "mouseReleased"] {
            c.call("Input.dispatchMouseEvent",json!({"type":kind,"x":point[0],"y":point[1],"button":"left","buttons":if kind=="mousePressed"{1}else{0},"clickCount":1}))?;
        }
    }
    Ok(())
}
pub(super) fn key(c: &mut Chrome, key: &str, code: u8, shift: bool) -> Result<()> {
    for kind in ["keyDown", "keyUp"] {
        let mut e = json!({"type":kind,"key":key,"code":key,"windowsVirtualKeyCode":code,"modifiers":if shift{8}else{0}});
        if key == "Enter" && kind == "keyDown" {
            e["text"] = json!("\r");
        }
        c.call("Input.dispatchKeyEvent", e)?;
    }
    Ok(())
}

fn check(c: &mut Chrome) -> Result<()> {
    assert_eq!(c.eval("mock.errors")?, json!([]));
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    Ok(())
}

pub(super) fn screenshot(c: &mut Chrome, name: &str) -> Result<()> {
    use base64::Engine;
    if env::var_os("CHAT_PROOF").is_some() {
        let shot = c.call(
            "Page.captureScreenshot",
            json!({"format":"png","fromSurface":true}),
        )?;
        fs::write(
            env::temp_dir()
                .join("interact")
                .join(format!("chat-{name}.png")),
            base64::engine::general_purpose::STANDARD
                .decode(shot["data"].as_str().ok_or("empty screen")?)?,
        )?;
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Chrome"]
async fn empty_inbox_search_and_filters() -> Result<()> {
    let mut c = fixture(1440, false).await?;
    c.eval("Object.values(mock.messages).forEach(rows=>rows.splice(0))")?;
    press(&mut c, "summary.nav-messages", false)?;
    c.wait("visible('#chat-preview-results .chat-placeholder')")?;
    screenshot(&mut c, "empty-popup")?;
    press(&mut c, "#chats-marketplace", false)?;
    c.wait("q('#chat-preview-results').textContent.includes('No chats about listings yet')")?;
    press(&mut c, "#chats-unread", false)?;
    c.wait("q('#chat-preview-results').textContent.includes('No unread chats')")?;
    press(&mut c, "#messages-menu .inbox-heading", false)?;
    // The new page may commit before its fixture helpers have loaded.
    c.wait("location.pathname==='/messages' && document.readyState==='complete' && !!window.cpChatUI && visible('.chat-page-thread .chat-placeholder button')")?;
    press(&mut c, "#page-chats-marketplace", false)?;
    press(&mut c, ".chat-page-thread .chat-placeholder button", false)?;
    c.wait("document.activeElement===q('.chat-page-list input') && q('#page-chats-user').ariaSelected==='true'")?;
    c.call("Input.insertText", json!({"text":"found"}))?;
    c.wait("visible('.chat-page-list [data-peer=\"9\"]')")?;
    assert_eq!(c.eval("mock.reads.length+mock.posts.length")?, 0);
    check(&mut c)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Chrome"]
async fn dock_and_restore() -> Result<()> {
    let mut c = fixture(1440, false).await?;
    c.eval("emit('cp-messages',{unreadCount:12})")?;
    c.wait("q('[data-unread-badge]').textContent==='9+'")?;
    // Type and select a filter in the same task as opening the disclosure,
    // before the browser delivers its asynchronous toggle event.
    c.eval(
        r#"(() => {
          q('summary.nav-messages').click();
          q('#chats-marketplace').click();
          const input=q('#messages-menu input[type=search]');
          input.value='found';
          input.dispatchEvent(new Event('input',{bubbles:true}));
        })()"#,
    )?;
    c.wait("visible('#messages-menu [data-peer=\"9\"]') && q('#messages-menu input').value==='found' && q('#chats-marketplace').ariaSelected==='true'")?;
    press(&mut c, "summary.nav-messages", false)?;
    c.wait("q('summary.nav-messages').getAttribute('aria-expanded')==='false' && !q('#messages-menu input').value")?;
    press(&mut c, "summary.nav-messages", false)?;
    c.wait("visible('#messages-menu [data-peer=\"2\"].unread') && !visible('#messages-menu [data-peer=\"3\"]')")?;
    assert_eq!(c.eval("q('#messages-menu .inbox-panel').offsetWidth")?, 360);
    c.eval("q('#chats-user').focus()")?;
    key(&mut c, "ArrowRight", 39, false)?;
    c.wait("document.activeElement.id==='chats-marketplace' && visible('#messages-menu [data-peer=\"3\"]') && !visible('#messages-menu [data-peer=\"2\"]')")?;
    key(&mut c, "End", 35, false)?;
    c.wait(
        "document.activeElement.id==='chats-unread' && visible('#messages-menu [data-peer=\"2\"]')",
    )?;
    assert_eq!(c.eval("mock.reads")?, json!([]));
    press(&mut c, "#messages-menu [data-peer='2']", false)?;
    c.wait("location.pathname==='/' && !q('#messages-menu').open && visible('.chat-window[data-user=\"2\"] textarea') && mock.reads.includes(2)")?;
    assert_eq!(c.eval("(()=>{const r=q('.chat-window').getBoundingClientRect();return [r.width,r.height,innerHeight-r.bottom]})()")?,json!([328,455,0]));
    screenshot(&mut c, "desktop")?;
    c.eval("q('.chat-window textarea').focus()")?;
    c.call("Input.insertText", json!({"text":"Unsent draft"}))?;
    press(&mut c, ".chat-window [data-minimize-chat]", false)?;
    c.wait(
        "visible('.chat-bubble[data-user=\"2\"] [data-restore-chat]') && !visible('.chat-window')",
    )?;
    c.eval("mock.reads=[];mock.arrive(2,'Still there?');mock.arrive(3,'New listing')")?;
    c.wait("q('.chat-bubble[data-user=\"2\"] [data-chat-count]')?.textContent==='1' && visible('.chat-bubble[data-user=\"3\"]')")?;
    assert_eq!(c.eval("mock.reads")?, json!([]));
    press(
        &mut c,
        ".chat-bubble[data-user='2'] [data-restore-chat]",
        false,
    )?;
    c.wait("visible('.chat-window[data-user=\"2\"]') && mock.reads.includes(2)")?;
    assert_eq!(c.eval("q('.chat-window textarea').value")?, "Unsent draft");
    for peer in [3, 4, 5] {
        press(
            &mut c,
            &format!("#profiles a[href='/messages?with={peer}']"),
            false,
        )?;
        c.wait(&format!(
            "visible('.chat-window[data-user=\"{peer}\"] textarea:enabled')"
        ))?;
    }
    c.wait("document.querySelectorAll('.chat-window:not([hidden])').length===3 && visible('.chat-bubble[data-user=\"2\"]')")?;
    c.wait("mock.reads.includes(3)")?;
    assert_eq!(c.eval("Object.values(sessionStorage).some(v=>v.includes('Unsent draft')||v.includes('New listing'))")?,false);
    screenshot(&mut c, "multiple")?;
    check(&mut c)?;
    visit(&mut c, "")?;
    c.wait("document.querySelectorAll('.chat-window:not([hidden])').length===3 && visible('.chat-bubble[data-user=\"2\"]')")?;
    c.resize(1024, 768)?;
    c.wait("[...document.querySelectorAll('.chat-window:not([hidden]),.chat-bubble')].every(n=>{const r=n.getBoundingClientRect();return r.width>0&&r.left>=0&&r.right<=innerWidth})")?;
    c.resize(1023, 768)?;
    c.wait("!visible('.chat-window') && !visible('.chat-bubble')")?;
    c.resize(1440, 844)?;
    c.wait("visible('.chat-window')")?;
    press(
        &mut c,
        ".chat-window[data-user='5'] [data-close-chat]",
        false,
    )?;
    c.wait("!q('.chat-window[data-user=\"5\"]') && !q('.chat-bubble[data-user=\"5\"]')")?;
    c.eval("emit('cp-block',{group:'users',id:4,blocked:true});mock.arrive(4,'Ignored')")?;
    c.wait("!q('.chat-window[data-user=\"4\"],.chat-bubble[data-user=\"4\"]') && visible('.chat-window[data-user=\"3\"]')")?;
    visit(&mut c, "?viewer=7")?;
    assert_eq!(
        c.eval("!!q('.chat-window,.chat-bubble') || mock.reads.length>0")?,
        false
    );
    press(&mut c, "#profiles [data-chat-name='@blocked']", false)?;
    c.wait("visible('.chat-blocked') && !visible('.chat-compose')")?;
    c.eval("document.dispatchEvent(new Event('cp-chat-signout'))")?;
    c.wait("!q('.chat-dock') && !sessionStorage.getItem('chronopin.chats:7')")?;
    check(&mut c)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Chrome"]
async fn restored_badges_and_idle_presence() -> Result<()> {
    let mut c = fixture(1440, false).await?;
    c.eval("mock.arrive(2,'Hello'); mock.arrive(3,'Bike')")?;
    visit(&mut c, "?restored=1")?;
    c.wait("document.querySelectorAll('.chat-bubble [data-chat-count]').length===2")?;
    // A read from this viewer in another tab should match the restored
    // conversation without opening it, leaving the other badge intact.
    c.eval("emit('cp-dm',{kind:'read',userId:1,messageId:11,conversationId:102})")?;
    c.wait("!q('.chat-bubble[data-user=\"2\"] [data-chat-count]') && visible('.chat-bubble[data-user=\"3\"] [data-chat-count]')")?;
    assert_eq!(c.eval("mock.reads.length")?, 0);
    check(&mut c)?;

    visit(&mut c, "messages?with=2")?;
    c.wait("visible('.chat-page-list [data-peer=\"2\"] .online') && visible('.chat-title .online') && visible('.chat-title small') && mock.reads.includes(2)")?;
    c.eval("Object.defineProperty(document,'hidden',{value:true,configurable:true}); emit('visibilitychange'); emit('cp-live-open'); mock.calls=[]")?;
    c.call(
        "Emulation.setVirtualTimePolicy",
        json!({"policy":"advance","budget":65000}),
    )?;
    c.wait("!q('.chat-preview-face.online, .chat-title small')")?;
    c.eval("q('#page-chats-marketplace').click();q('#page-chats-user').click()")?;
    assert_eq!(
        c.eval("visible('.chat-page-list [data-peer=\"2\"]') && !q('.chat-preview-face.online') && !mock.calls.length")?,
        true
    );
    c.eval("delete document.hidden; emit('visibilitychange')")?;
    c.call(
        "Emulation.setVirtualTimePolicy",
        json!({"policy":"advance","budget":1000}),
    )?;
    c.wait("visible('.chat-page-list [data-peer=\"2\"] .online') && visible('.chat-title small')")?;
    check(&mut c)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Chrome"]
async fn queued_camera_attachments() -> Result<()> {
    let photo = heic_rs::Image::zeroed(64, 32, heic_rs::PixelLayout::Rgb8, 2048).unwrap();
    let bytes = heic_rs::encode(&photo, &heic_rs::EncodeOptions::lossless()).unwrap();
    for (width, touch) in [(1440, false), (390, true)] {
        let mut c = fixture(width, touch).await?;
        visit(&mut c, "messages?with=2")?;
        c.wait("q('.chat-compose textarea')?.disabled===false")?;
        c.eval(&format!(
            "window.cameraBytes=new Uint8Array({})",
            json!(bytes)
        ))?;
        c.eval(r#"(()=>{
          const original=window.fetch;
          window.fetch=async (url,init)=>{
            if(url!=='/api/messages/media')return original(url,init);
            const file=init.body.get('file');
            mock.uploads.push(file.name);
            if(mock.uploads.length===1)await new Promise(done=>mock.resume=done);
            return Response.json({name:'message/'+file.name.split('.')[0]+'.jpg'},{status:201});
          };
          const pick=q('.chat-compose input[type=file]'), dt=new DataTransfer();
          for(let i=0;i<10;i++)dt.items.add(new File([cameraBytes],i+'.HEIC',{type:i%2?'image/heic':''}));
          pick.files=dt.files;
          pick.dispatchEvent(new Event('change'));
        })()"#)?;
        c.wait(
            "!!mock.resume && document.querySelectorAll('.chat-draft[aria-busy=true]').length===10",
        )?;
        assert_eq!(c.eval("mock.uploads")?, json!(["0.HEIC"]));
        c.eval("q('.chat-compose').requestSubmit()")?;
        assert_eq!(c.eval("mock.posts.length")?, 0);
        press(
            &mut c,
            ".chat-draft:nth-child(2) [data-remove-photo]",
            touch,
        )?;
        assert_eq!(c.eval("q('.chat-compose [type=submit]').disabled")?, true);
        c.eval("mock.resume()")?;
        c.wait("mock.uploads.length===9 && !q('.chat-compose [type=submit]').disabled")?;
        assert_eq!(c.eval("mock.uploads.includes('1.HEIC')")?, false);
        press(&mut c, ".chat-compose [type=submit]", touch)?;
        c.wait("mock.posts.length===1 && !q('.chat-draft')")?;
        let expected: Vec<_> = (0..10)
            .filter(|i| *i != 1)
            .map(|i| format!("message/{i}.jpg"))
            .collect();
        assert_eq!(c.eval("mock.posts[0].images")?, json!(expected));
        check(&mut c)?;
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Chrome"]
async fn compose_and_reply() -> Result<()> {
    let mut c = fixture(1440, false).await?;
    visit(&mut c, "messages?with=2")?;
    c.wait("visible('.chat-page-list [data-peer=\"2\"]') && visible('[data-message=\"3\"] [data-action=Reply]')")?;
    assert_eq!(c.eval("q('.chat-page-list').offsetWidth")?, 360);
    assert_eq!(c.eval("q('.chat-page-thread [data-message=\"3\"]').textContent.includes(mock.messages[2][1].body)")?,true);
    assert_eq!(c.eval("!!q('.chat-dock')")?, false);
    screenshot(&mut c, "inbox")?;
    let reply = "[data-message='3'] [data-action=Reply]";
    press(&mut c, reply, false)?;
    c.wait("visible('.reply-preview') && document.activeElement===q('.chat-compose textarea')")?;
    key(&mut c, "Escape", 27, false)?;
    c.wait("!visible('.reply-preview')")?;
    press(&mut c, reply, false)?;
    c.call("Input.insertText", json!({"text":"Meet me"}))?;
    key(&mut c, "Enter", 13, true)?;
    c.call("Input.insertText", json!({"text":"at six"}))?;
    c.eval("q('.chat-compose textarea').dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',isComposing:true,bubbles:true}))")?;
    assert_eq!(c.eval("mock.posts.length")?, 0);
    assert_eq!(
        c.eval("q('.chat-compose textarea').value")?,
        "Meet me\nat six"
    );
    key(&mut c, "Enter", 13, false)?;
    c.wait("mock.posts.length===1 && !visible('.reply-preview') && q('.chat-compose textarea').value===''")?;
    let sent = c.eval("mock.posts[0]")?;
    assert_eq!(sent["peer"], 2);
    assert_eq!(sent["replyToId"], 3);
    assert_eq!(sent["body"], "Meet me\nat six");
    c.eval("mock.failNext=true;q('.chat-compose textarea').focus()")?;
    c.call("Input.insertText", json!({"text":"I'll try again"}))?;
    key(&mut c, "Enter", 13, false)?;
    c.wait("visible('.chat-retry')")?;
    press(&mut c, ".chat-retry", false)?;
    c.wait("mock.posts.length===3 && !visible('.chat-retry')")?;
    assert_eq!(c.eval("mock.posts[1].body===mock.posts[2].body && mock.messages[2].filter(m=>m.body===mock.posts[1].body).length===1")?,true);
    c.eval("mock.attach('.chat-compose input[type=file]')")?;
    c.wait("mock.uploads.length===1 && visible('[data-remove-photo]')")?;
    press(&mut c, "[data-remove-photo]", false)?;
    c.wait("!visible('[data-remove-photo]')")?;
    c.eval("mock.attach('.chat-compose input[type=file]')")?;
    c.wait("mock.uploads.length===2 && !q('.chat-compose [type=submit]').disabled")?;
    press(&mut c, ".chat-compose [type=submit]", false)?;
    c.wait("mock.posts.length===4 && visible('[data-view-photo]')")?;
    assert_eq!(
        c.eval("mock.posts[3].images")?,
        json!(["message/1-draft.png"])
    );
    press(&mut c, "[data-view-photo]", false)?;
    c.wait("visible('.chat-photo-viewer')")?;
    key(&mut c, "Escape", 27, false)?;
    c.wait("!visible('.chat-photo-viewer')")?;
    // Hold a real press across an inbox refresh. Replacing the anchor between
    // pointerdown and pointerup used to send the click to its parent instead.
    let point = hit_point(&mut c, ".chat-page-list [data-peer='4']")?;
    for kind in ["mouseMoved", "mousePressed"] {
        c.call("Input.dispatchMouseEvent",json!({"type":kind,"x":point[0],"y":point[1],"button":"left","buttons":if kind=="mousePressed"{1}else{0},"clickCount":1}))?;
    }
    c.eval("window.callsBefore=mock.calls.length;mock.arrive(5,'Other chat')")?;
    c.wait("mock.calls.slice(callsBefore).some(([path])=>path==='/api/messages') && !q('.chat-page-list [aria-busy=true]')")?;
    assert_eq!(c.eval("!!q('.chat-bubble,.chat-window')")?, false);
    c.call("Input.dispatchMouseEvent",json!({"type":"mouseReleased","x":point[0],"y":point[1],"button":"left","buttons":0,"clickCount":1}))?;
    c.wait(r#"location.search==='?with=4' && visible('[data-message="5"]') && !q('[data-message="3"]')"#)?;
    c.wait(r#"q('.chat-page-list [data-peer="5"]')?.textContent.includes('Other chat')"#)?;
    press(&mut c, "#page-chats-marketplace", false)?;
    c.wait("visible('.chat-page-list [data-peer=\"3\"]')")?;
    press(&mut c, ".chat-page-list [data-peer='3']", false)?;
    c.wait("visible('.chat-listing button')")?;
    press(&mut c, ".chat-listing a", false)?;
    c.wait("q('.chat-sheet[open]')?.textContent.includes('Lightweight alloy frame')")?;
    key(&mut c, "Escape", 27, false)?;
    c.wait("!q('.chat-sheet[open]')")?;
    press(&mut c, ".chat-listing button", false)?;
    c.wait("visible('.chat-rate [role=radio]') && q('.chat-rate-submit').disabled")?;
    press(&mut c, ".chat-rate [role=radio]:nth-child(4)", false)?;
    key(&mut c, "ArrowRight", 39, false)?;
    c.wait("q('.chat-rate [role=radio]:last-child').ariaChecked==='true'")?;
    press(&mut c, ".chat-rate [aria-pressed]", false)?;
    press(&mut c, ".chat-rate-submit", false)?;
    c.wait("mock.rating?.userId===3 && mock.rating.stars===5 && mock.rating.tags.length===1 && visible('.chat-listing button[title]')")?;
    c.eval("window.dispatchEvent(new PageTransitionEvent('pagehide',{persisted:true}))")?;
    c.wait("!visible('.chat-page')")?;
    c.eval(
        "mock.viewer=7;window.dispatchEvent(new PageTransitionEvent('pageshow',{persisted:true}))",
    )?;
    c.wait("visible('.chat-page a[href=\"/login\"]') && !q('.chat-thread')")?;
    check(&mut c)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Chrome"]
async fn retry_stays_under_pointer_during_reconnect() -> Result<()> {
    let mut c = fixture(1440, false).await?;
    visit(&mut c, "messages?with=4")?;
    c.wait("!!q('.chat-compose textarea:enabled') && !!q('.chat-list article')")?;
    c.eval("mock.seen(4,5);mock.failNext=true;q('.chat-compose textarea').focus()")?;
    c.call("Input.insertText", json!({"text":"Try again"}))?;
    key(&mut c, "Enter", 13, false)?;
    c.wait("visible('.chat-seen') && visible('.chat-retry')")?;

    // A peer's reply advances their read position on the server. Deliver
    // the live message first, then its HTTP snapshot during a real press.
    c.eval("mock.arrive(4,'Got it');mock.readReceipt=mock.messages[4].at(-1).id")?;
    c.wait("q('.chat-list article:last-child')?.textContent.includes('Got it')")?;
    let point = hit_point(&mut c, ".chat-retry")?;
    c.call(
        "Input.dispatchMouseEvent",
        json!({"type":"mousePressed","x":point[0],"y":point[1],"button":"left","buttons":1,"clickCount":1}),
    )?;
    c.eval("mock.intro=q('.chat-pagination > :first-child');emit('cp-live-open')")?;
    c.wait("!mock.intro.isConnected && !q('.chat-seen')")?;
    assert_eq!(c.eval("mock.posts.length")?, 1);
    c.call(
        "Input.dispatchMouseEvent",
        json!({"type":"mouseReleased","x":point[0],"y":point[1],"button":"left","buttons":0,"clickCount":1}),
    )?;
    c.wait("!q('.chat-retry') && q('.chat-list article:last-child')?.textContent.includes('Try again')")?;
    assert_eq!(
        c.eval("mock.posts.map(p=>p.body)")?,
        json!(["Try again", "Try again"])
    );
    check(&mut c)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Chrome"]
async fn delivery_interrupted_after_commit() -> Result<()> {
    let mut c = fixture(1440, false).await?;
    visit(&mut c, "messages?with=2")?;
    c.wait("!!q('.chat-compose textarea:enabled') && mock.reads.length===1")?;
    // Losing a response after the server saved a message is distinct from a
    // rejected request. Reopening the stream must retire just that retry.
    c.eval(
        r#"(()=>{
        const real=window.fetch;
        window.fetch=async(url,init={})=>{
            const response=await real(url,init);
            if(url==='/api/messages/2'&&init.method==='POST'&&mock.loseResponse) {
                mock.loseResponse=false;
                throw new TypeError('connection lost after saving');
            }
            if(url==='/api/messages/2/read'&&mock.holdRead){
                mock.holdRead=false;
                await new Promise(resolve=>mock.releaseRead=resolve);
            }
            return response;
        };
        mock.send=body=>{
            const input=q('.chat-compose textarea');
            input.value=body;
            input.dispatchEvent(new Event('input'));
            q('.chat-compose').requestSubmit();
        };
        // "Hi" already exists in the thread. A previous identical row
        // must never confirm a new send.
        mock.loseResponse=true;
        mock.send('Hi');
    })()"#,
    )?;
    c.wait("visible('.chat-retry') && mock.messages[2].length===3")?;
    c.eval("emit('cp-live-open')")?;
    c.wait("!q('.chat-retry') && document.querySelectorAll('.chat-list article').length===3")?;
    assert_eq!(c.eval("mock.posts.length")?, 1);
    // A manual retry before the live connection returns also checks the
    // history before posting. Intentional repeated sends are still allowed.
    c.eval("mock.loseResponse=true;mock.send('Hi')")?;
    c.wait("visible('.chat-retry')")?;
    press(&mut c, ".chat-retry", false)?;
    c.wait("!q('.chat-retry') && document.querySelectorAll('.chat-list article').length===4")?;
    assert_eq!(c.eval("mock.posts.length")?, 2);
    c.eval("mock.failNext=true;mock.send('Hi')")?;
    c.wait("visible('.chat-retry')")?;
    c.eval("mock.send('Hi')")?;
    c.wait("document.querySelectorAll('.chat-list article').length===5")?;
    assert_eq!(c.eval("visible('.chat-retry')")?, true);
    // The server handled the first receipt, but its response and a second
    // incoming message crossed in transit. Read the second message too.
    c.eval("mock.holdRead=true;mock.arrive(2,'First')")?;
    c.wait("!!mock.releaseRead")?;
    c.eval("mock.arrive(2,'Second');mock.releaseRead()")?;
    c.wait("mock.reads.length===3")?;
    check(&mut c)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Chrome"]
async fn phone_navigation() -> Result<()> {
    let mut c = fixture(390, true).await?;
    visit(&mut c, "messages")?;
    c.wait("visible('.chat-page-list [data-peer=\"2\"]') && !visible('.chat-page-thread')")?;
    c.eval("document.documentElement.dataset.theme='light'")?;
    phone_size(&mut c, 320, 568)?;
    c.wait("document.documentElement.scrollWidth<=innerWidth && [...document.querySelectorAll('.chat-page-list [role=tab]')].every(e=>e.getBoundingClientRect().right<=innerWidth && e.getBoundingClientRect().height>=36)")?;
    phone_size(&mut c, 390, 844)?;
    screenshot(&mut c, "phone-list")?;
    press(&mut c, ".chat-page-list [data-peer='2']", true)?;
    c.wait("location.search==='?with=2' && visible('.chat-page-thread [data-back-chat]') && visible('[data-message=\"3\"]') && !visible('.chat-page-list')")?;
    screenshot(&mut c, "phone-thread")?;
    for (width, height) in [(320, 568), (390, 844), (844, 390)] {
        phone_size(&mut c, width, height)?;
        c.wait("document.documentElement.scrollWidth<=innerWidth+1 && [...document.querySelectorAll('.chat-compose button,.chat-compose textarea,[data-back-chat]')].filter(e=>e.getClientRects().length).every(e=>{const r=e.getBoundingClientRect();return r.left>=0 && r.right<=innerWidth+1 && r.top>=0 && r.bottom<=innerHeight+1})")?;
    }
    phone_size(&mut c, 390, 844)?;
    press(&mut c, "[data-chat-emoji]", true)?;
    c.wait("visible('.chat-emoji-picker button')")?;
    press(&mut c, ".chat-emoji-picker button", true)?;
    c.wait("mock.posts.length===1 && !visible('.chat-emoji-picker')")?;
    assert_eq!(
        c.eval("mock.posts[0].peer===2 && !!mock.posts[0].body")?,
        true
    );
    press(&mut c, "[data-message='3'] [data-action=Menu]", true)?;
    c.wait("visible('#message-actions [data-action=Report]')")?;
    press(&mut c, "#message-actions [data-action=Report]", true)?;
    c.wait("visible('#message-actions [data-action=spam]')")?;
    press(&mut c, "#message-actions [data-action=spam]", true)?;
    c.wait("mock.report?.reason==='spam'")?;
    key(&mut c, "Escape", 27, false)?;
    check(&mut c)?;
    press(&mut c, ".chat-page-thread [data-back-chat]", true)?;
    c.wait("location.pathname==='/messages' && !location.search && visible('.chat-page-list [data-peer=\"2\"]') && !visible('.chat-page-thread')")?;
    visit(&mut c, "")?;
    press(&mut c, "#profiles [data-chat-name='@peer']", true)?;
    c.wait("location.pathname==='/messages' && document.readyState==='complete' && !!window.visible && visible('.chat-page-thread [data-back-chat]') && !visible('.chat-dock')")?;
    press(&mut c, ".chat-page-thread [data-back-chat]", true)?;
    c.wait("location.pathname==='/' && document.readyState==='complete' && !!window.visible && visible('#profiles')")?;
    check(&mut c)
}

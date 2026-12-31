//! Authenticated delivery tests against a disposable media fixture.
//! The regular layout fixture is read-only.
use super::chat::{key, press, screenshot};
use super::*;

async fn session(port: u16, blob: u16, role: &str, page: &str, width: i32) -> Result<Chrome> {
    let mut c = Chrome::launch(port)?;
    let login = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()?
        .post(format!("{}auth/local", c.base))
        .json(&json!({"email":format!("{role}pages@example.invalid"),
                     "password":env::var("CHRONOPIN_FIXTURE_PASSWORD")?}))
        .send()
        .await?
        .error_for_status()?
        .json::<Value>()
        .await?;
    c.media_port = Some(blob);
    c.resize(width, 844)?;
    c.call("Page.bringToFront", json!({}))?;
    c.call(
        "Emulation.setFocusEmulationEnabled",
        json!({"enabled":true}),
    )?;
    c.call(
        "Emulation.setTouchEmulationEnabled",
        json!({"enabled":width<500}),
    )?;
    c.call("Network.setCookie",json!({"url":c.base,"name":"token","value":login["token"].as_str().ok_or("Missing fixture session")?,"httpOnly":true,"path":"/"}))?;
    c.call(
        "Page.addScriptToEvaluateOnNewDocument",
        json!({"source":r#"
        window.q=s=>document.querySelector(s);
        window.events=[];
        window.streams=0;
        document.addEventListener('cp-dm',e=>events.push(e.detail));
        document.addEventListener('cp-live-open',()=>streams++);
    "#}),
    )?;
    c.call("Page.navigate", json!({"url":format!("{}{page}",c.base)}))?;
    c.wait("document.readyState==='complete' && !!window.cpOpenChat && window.streams>0")?;
    if page.starts_with("messages") {
        c.wait("!!q('.chat-compose textarea:enabled')")?;
        assert_eq!(
            c.eval("q('[data-messages-page]').dataset.images")?,
            format!("http://127.0.0.1:{blob}/thumb/message/")
        );
    }
    Ok(c)
}

fn send(c: &mut Chrome, body: &str, touch: bool) -> Result<()> {
    press(c, ".chat-compose textarea", touch)?;
    c.call("Input.insertText", json!({"text":body}))?;
    press(c, ".chat-compose [type=submit]", touch)
}
fn offline(c: &mut Chrome, offline: bool) -> Result<()> {
    c.call(
        "Network.emulateNetworkConditions",
        json!({"offline":offline,"latency":0,"downloadThroughput":-1,"uploadThroughput":-1}),
    )?;
    c.wait(if offline {
        "!navigator.onLine"
    } else {
        "navigator.onLine"
    })
}

fn photo_controls(c: &mut Chrome) -> Result<()> {
    c.wait("q('.chat-list article:last-child [data-view-photo] img')?.naturalWidth===240")?;
    let pos = c.eval(
        r#"(()=>{
        window.preview=q('.chat-list article:last-child [data-view-photo]');
        preview.scrollIntoView({block:'center',behavior:'instant'});
        const b=preview.getBoundingClientRect();
        return [b.left+b.width/2,b.top+b.height/2];
    })()"#,
    )?;
    for (kind, state) in [
        ("mouseMoved", "hover"),
        ("mousePressed", "active"),
        ("mouseReleased", ""),
    ] {
        c.call("Input.dispatchMouseEvent",json!({"type":kind,"x":pos[0],"y":pos[1],"button":"left","buttons":if kind=="mousePressed"{1}else{0},"clickCount":1}))?;
        if !state.is_empty() {
            c.wait(&format!("preview.matches(':{state}') && getComputedStyle(preview.firstChild).filter!=='none'"))?;
        }
    }
    c.wait("!!q('.chat-photo-viewer[open] .chat-button:focus')")?;
    key(c, "Escape", 27, false)?;
    c.wait("!q('.chat-photo-viewer[open]') && document.activeElement===preview")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Chrome, disposable reader/admin accounts and a loopback media server"]
async fn image_delivery_and_reconnect() -> Result<()> {
    let fixture = fixture::media().await?;
    let (port, blob) = (fixture.port, fixture.blob);
    let mut sender = session(port, blob, "reader", "messages?with=994001", 1440).await?;
    let mut mirror = session(port, blob, "admin", "about", 1440).await?;
    // Browser-generated PNGs exercise the actual multipart parser, server
    // encoder, blob storage, conversation API and recipient image decoder.
    sender.eval(r#"(async()=>{
       const transfer=async(w,h,name)=>{
         const canvas=document.createElement('canvas');
         canvas.width=w;canvas.height=h;
         const ctx=canvas.getContext('2d');
         ctx.fillStyle='#395ec3';ctx.fillRect(0,0,w,h);
         ctx.fillStyle='#fff';ctx.font='bold 20px sans-serif';ctx.textAlign='center';ctx.fillText(name,w/2,h/2+7);
         const blob=await new Promise(r=>canvas.toBlob(r,'image/png'));
         const dt=new DataTransfer();
         dt.items.add(new File([blob],name+'.png',{type:'image/png'}));
         return dt;
       };
       const clipboardData=await transfer(240,140,'Pasted');
       q('.chat-compose textarea').dispatchEvent(new ClipboardEvent('paste',{clipboardData,bubbles:true,cancelable:true}));
       window.drag=await transfer(120,160,'Dropped');
       q('.chat-thread').dispatchEvent(new DragEvent('dragover',{dataTransfer:drag,bubbles:true,cancelable:true}));
    })()"#)?;
    sender.wait("!q('.chat-drop').hidden && !!q('.chat-draft')")?;
    sender.eval("q('.chat-thread').dispatchEvent(new DragEvent('drop',{dataTransfer:drag,bubbles:true,cancelable:true}))")?;
    sender.wait("q('.chat-drop').hidden && document.querySelectorAll('.chat-draft[aria-busy=false]').length===2 && !q('.chat-compose [type=submit]').disabled")?;
    let marker = rand::random::<u32>();
    let body = format!("Both photos {marker}");
    send(&mut sender, &body, false)?;
    sender.wait(&format!(
        "q('.chat-list article:last-child')?.textContent.includes({body:?}) && !q('.chat-outgoing')"
    ))?;
    photo_controls(&mut sender)?;
    mirror.wait("!!q('.chat-bubble[data-user=\"994002\"] [data-chat-count]')")?;
    let mut recipient = session(port, blob, "admin", "messages?with=994002", 390).await?;
    recipient.wait(&format!(
        "q('.chat-list article:last-child')?.textContent.includes({body:?})"
    ))?;
    recipient.wait(r#"JSON.stringify([...document.querySelectorAll('.chat-list article:last-child [data-view-photo] img')].map(i=>[i.naturalWidth,i.naturalHeight]))==='[[240,140],[120,160]]'"#)?;
    screenshot(&mut recipient, "real-delivery")?;
    press(
        &mut recipient,
        ".chat-list article:last-child [data-view-photo]:last-child",
        true,
    )?;
    recipient.wait("q('.chat-photo-viewer[open] img')?.naturalWidth===120")?;
    key(&mut recipient, "Escape", 27, false)?;
    recipient.wait("!q('.chat-photo-viewer[open]')")?;
    mirror.wait("events.some(e=>e.kind==='read') && !q('.chat-bubble[data-user=\"994002\"] [data-chat-count]')")?;
    sender.wait("!!q('.chat-list article:last-child .chat-seen')")?;
    println!("Pasted and dropped images decoded on the phone, receipt synced across sessions");

    // Failed sends are manual retries. Coming online should retrieve the
    // other side's latest response without automatically posting the draft.
    offline(&mut sender, true)?;
    let pending = format!("Waiting to reconnect {marker}");
    send(&mut sender, &pending, false)?;
    sender.wait("!!q('.chat-retry')")?;
    let reply = format!("The photos arrived {marker}");
    send(&mut recipient, &reply, true)?;
    recipient.wait(&format!(
        "q('.chat-list article:last-child')?.textContent.includes({reply:?})"
    ))?;
    offline(&mut sender, false)?;
    sender.wait(&format!(
        "q('.chat-list article:last-child')?.textContent.includes({reply:?}) && !!q('.chat-retry')"
    ))?;
    // Reconnection can redraw the thread and scroll on image load. Listen
    // in capture on the document so a replacement button is observable too.
    sender.call("Page.bringToFront", json!({}))?;
    sender.eval(&format!(r#"(() => {{
        window.retryClicks=[];
        document.addEventListener('click',event=>{{
            const row=event.target.closest('.chat-retry')?.closest('.chat-outgoing');
            if(row?.querySelector('p')?.textContent==={pending:?}) retryClicks.push(event.isTrusted);
        }},true);
    }})()"#))?;
    sender.wait(r#"(async()=>{
        const photos=[...document.querySelectorAll('.chat-list article:nth-last-child(2) [data-view-photo] img')];
        if(photos.length!==2 || photos.some(img=>!img.complete || !img.naturalWidth))return false;
        await Promise.all(photos.map(img=>img.decode()));
        const button=q('.chat-outgoing .chat-retry:enabled');
        if(!button || document.hidden || !document.hasFocus())return false;
        button.scrollIntoView({block:'center',inline:'nearest',behavior:'instant'});
        await new Promise(requestAnimationFrame);
        const before=button.getBoundingClientRect();
        await new Promise(requestAnimationFrame);
        const r=button.getBoundingClientRect(), x=r.left+r.width/2, y=r.top+r.height/2;
        return photos.every(img=>img.isConnected) && button===q('.chat-outgoing .chat-retry:enabled') &&
            before.x===r.x && before.y===r.y && before.width===r.width && before.height===r.height &&
            button.contains(document.elementFromPoint(x,y));
    })()"#)?;
    press(&mut sender, ".chat-outgoing .chat-retry", false)?;
    sender.wait("retryClicks.length>0 && !q('.chat-retry') && !q('.chat-outgoing')")?;
    assert_eq!(
        sender.eval("retryClicks")?,
        json!([true]),
        "Expected one trusted retry click"
    );
    recipient.wait(&format!(
        "q('.chat-list article:last-child')?.textContent.includes({pending:?})"
    ))?;
    let history = recipient.eval(
        "fetch('/api/messages/994002').then(r=>r.json()).then(d=>d.messages.map(m=>m.body))",
    )?;
    assert_eq!(
        history
            .as_array()
            .ok_or("missing thread")?
            .iter()
            .filter(|s| **s == pending)
            .count(),
        1
    );
    println!("Offline send retried once and the recipient reopened one saved copy");
    for c in [sender, recipient, mirror] {
        assert!(c.errors.is_empty(), "{:?}", c.errors);
    }
    Ok(())
}

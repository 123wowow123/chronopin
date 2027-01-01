//! No HTTP server, credentials or live data. All writes pass through a mock
//! with the methods and response shapes in social.rs, comments.rs and media.rs.
use super::*;

const FIXTURE: &str = r##"(()=>{
  window.EventSource=undefined;
  Object.defineProperty(document,'cookie',{value:'',writable:true,configurable:true});
  document.documentElement.lang='en';
  document.body.innerHTML=
    '<div id="inbox"></div><div data-pin-page><article class="pin-story">'+
    '<button class="card-menu" aria-label="Pin actions" data-menu-pin="42" data-author-id="7" data-author-name="@Pat" data-company-id="8" data-company-name="Firm">Menu</button>'+
    '<button id="like" aria-pressed="false" data-toggle="/api/pins/42/like" data-like-picker=""><svg height="16" width="16"></svg><span data-count>100</span></button>'+
    '<button id="watch" aria-pressed="false" data-toggle="/api/pins/42/favorite">Watch <span data-count>4</span></button></article>'+
    '<button id="thread" data-toggle="/api/pins/42/thread-watch" aria-pressed="false">Thread</button>'+
    '<div data-pin-main-end><div class="relation"><a href="#">Pat</a>'+
    '<button data-relation="/api/users/7/follow" data-method="POST">Follow</button>'+
    '<button data-relation="/api/users/7/block" data-method="PUT">Block</button><span role="status"></span></div></div>'+
    '<section id="comments"><ul><li><article id="comment-15"><span class="comment-avatar"></span><div><div class="comment-byline">@SamJones</div>'+
    '<div class="comment-row"><div class="comment-bubble">Interesting<span class="comment-counts" data-counts="{&quot;love&quot;:2,&quot;wow&quot;:3,&quot;haha&quot;:1}"></span></div>'+
    '<span class="comment-actions" data-comment-pin="42" data-comment-id="15" data-author-id="9" data-author-name="@Sam" data-can-delete="true" data-can-block="true" data-reportable="true" hidden>'+
    '<button class="comment-react" data-mine="" aria-label="Choose a reaction">React</button>'+
    '<button class="comment-reply" aria-controls="reply-15" aria-expanded="false">Reply</button><button class="comment-menu" aria-label="More actions">Options</button></span>'+
    '</div><form id="reply-15" data-request="comment" method="post" action="/api/pins/42/comment" hidden><input type="hidden" name="parentCommentId" value="15">'+
    '<textarea name="text" rows="2" required></textarea><button type="button" data-cancel-reply>Cancel</button><button type="submit" disabled>Reply</button><span role="status"></span></form>'+
    '<div class="comment-fallback"></div></div></article><ul><li><article id="comment-16">Surviving reply</article></li></ul></li></ul></section>'+
    '<section id="photos"><article data-photo-endpoint="pins/42/photos/5"><img alt="Test photo">'+
    '<span class="photo-counts"></span><form data-request="reaction"><select name="reaction"><option value="">None</option><option>sad</option></select><button>Apply</button><span role="status"></span></form>'+
    '<button class="photo-flag">Flag</button><div role="menu" hidden><button data-reason="wrong">Wrong</button><button data-reason="private">Private</button></div></article></section>'+
    '<article class="pin-card"><button class="card-menu" data-menu-pin="42">Same pin</button></article></div>';
  window.el=s=>document.querySelector(s);
  window.tap=s=>el(s).click();
  window.keys=(s,key)=>el(s).dispatchEvent(new KeyboardEvent('keydown',{key,bubbles:true,cancelable:true}));
  window.testState={hidden:false,blocking:false,bad:false,writes:[],unexpected:[]};
  window.fetch=async(path,opts={})=>{
    const method=opts.method||'GET', body=JSON.parse(opts.body||'{}'), state=testState;
    const ok=data=>new Response(JSON.stringify(data),{status:200});
    const empty=()=>new Response(null,{status:204});
    if(method==='GET'){
      if(path==='/api/users/me')return ok({id:12});
      if(path==='/api/users/me/not-interested')return ok(state.hidden?[42]:[]);
      if(path==='/api/users/me/blocks')return ok(state.blocking?[{id:7}]:[]);
      if(path==='/api/users/me/company-blocks')return ok([]);
    }
    const key=method+' '+path;
    state.writes.push([key,body]);
    if(state.bad){state.bad=false;return new Response('{}',{status:503})}
    switch(key) {
      case 'POST /api/pins/42/like':return ok({hasLike:true,myReaction:body.reaction,likeCount:1250});
      case 'DELETE /api/pins/42/like':return ok({hasLike:false,likeCount:1249});
      case 'POST /api/pins/42/favorite':return ok({hasFavorite:true,favoriteCount:7});
      case 'DELETE /api/pins/42/favorite':return ok({hasFavorite:false,favoriteCount:6});
      case 'POST /api/pins/42/thread-watch':
      case 'DELETE /api/pins/42/thread-watch':return ok({watching:method==='POST',pinIds:[42,43]});
      case 'POST /api/users/7/follow':
      case 'DELETE /api/users/7/follow':return ok({following:method==='POST'});
      case 'PUT /api/users/7/block':state.blocking=true;return ok({blocked:true});
      case 'DELETE /api/users/7/block':state.blocking=false;return empty();
      case 'PUT /api/pins/42/not-interested':state.hidden=true;return ok({notInterested:true});
      case 'DELETE /api/pins/42/not-interested':state.hidden=false;return empty();
      case 'PUT /api/pins/42/comment/15/reaction':
        return ok({myReaction:body.reaction,reactions:body.reaction?{[body.reaction]:2}:{}});
      case 'POST /api/pins/42/comment/15/report':return ok({reported:true});
      case 'DELETE /api/pins/42/comment/15':return empty();
      case 'PUT /api/pins/42/photos/5/reaction':
        return ok({myReaction:body.reaction,reactions:body.reaction?{[body.reaction]:3}:{}});
      case 'POST /api/pins/42/photos/5/flag':return ok({flagged:true,hidden:false});
      default:state.unexpected.push(key);throw Error(key);
    }
  };
})()"##;

#[test]
#[ignore = "requires Chrome"]
fn card_toggles() -> Result<()> {
    let mut c = Chrome::launch(0)?;
    c.resize(390, 844)?;
    c.eval(FIXTURE)?;
    c.eval(&format!(
        "document.head.appendChild(document.createElement('style')).textContent={}",
        json!(concat!(
            include_str!("../../static/cards.css"),
            include_str!("../../static/pin-discussion.css")
        ))
    ))?;
    c.eval(concat!(
        include_str!("../../static/timeline.js"),
        "\n;",
        include_str!("../../static/cards.js"),
        "\n;",
        include_str!("../../static/pin-discussion.js"),
        "\n;",
        include_str!("../../static/forms.js")
    ))?;
    // A failed write must release the control without changing its count.
    c.eval("testState.bad=true;tap('#watch');tap('#watch')")?;
    c.wait("!!el('[role=alert]')&&!el('#watch').disabled")?;
    assert_eq!(c.eval("testState.writes.length===1 && el('#watch').ariaPressed==='false' && el('#watch [data-count]').textContent==='4'")?,true);
    c.eval(r#"window.watchEffects=0;new MutationObserver(rows=>{
      for(const row of rows)for(const node of row.addedNodes)if(node.classList?.contains('watch-reaction'))watchEffects++;
    }).observe(el('#watch'),{childList:true});tap('#watch')"#)?;
    c.wait("el('#watch').ariaPressed==='true' && el('#watch [data-count]').dataset.count==='7'")?;
    c.wait("watchEffects===(matchMedia('(prefers-reduced-motion: reduce)').matches?0:1)")?;
    c.eval("tap('#thread')")?;
    c.wait("el('#thread').ariaPressed==='true' && el('#watch [data-count]').dataset.count==='7'")?;
    assert_eq!(c.eval("el('#thread').title")?, "Stop watching this thread");
    c.eval("tap('#thread')")?;
    c.wait("el('#watch').ariaPressed==='false' && el('#watch [data-count]').dataset.count==='6'")?;
    c.eval("tap('#like')")?;
    c.wait("!!el('#like [data-emoji=love]') && el('#like [data-count]').dataset.count==='1250'")?;
    c.eval("keys('#like','ArrowUp');tap('[data-reaction=wow]')")?;
    c.wait("!!el('#like [data-emoji=wow]') && el('#like [data-count]').dataset.count==='1250'")?;
    c.eval("keys('#like','ArrowUp');tap('[data-reaction=wow]')")?;
    c.wait("!el('#like [data-emoji]') && el('#like').ariaPressed==='false' && el('#like [data-count]').dataset.count==='1249'")?;

    for (method, text) in [("DELETE", "Unfollow"), ("POST", "Follow")] {
        c.eval(r#"tap('[data-relation$="/follow"]')"#)?;
        c.wait(&format!(r#"el('[data-relation$="/follow"]').dataset.method==='{method}' && el('[data-relation$="/follow"]').textContent==='{text}'"#))?;
    }
    c.eval("tap('.pin-story .card-menu')")?;
    c.wait("!!el('[data-action=interest]')")?;
    c.eval("tap('[data-action=interest]')")?;
    c.wait("testState.hidden && !el('.pin-card') && !!el('.pin-story')")?;
    c.eval("tap('.pin-story .card-menu')")?;
    c.wait("el('[data-action=interest]')?.textContent.includes('Show this pin again')===true")?;
    c.eval("tap('[data-action=interest]')")?;
    c.wait("!testState.hidden && !el('#pin-actions')")?;
    c.eval("tap('.pin-story .card-menu')")?;
    c.wait("!!el('[data-action=user]')")?;
    c.eval("tap('[data-action=user]');tap('[data-action=confirm]')")?;
    c.wait(r#"testState.blocking && !el('[data-relation$="/follow"]') && el('[data-relation$="/block"]').textContent==='Unblock'"#)?;
    c.eval("tap('.pin-story .card-menu')")?;
    c.wait("el('[data-action=user]')?.textContent.includes('Unblock')===true")?;
    c.eval("tap('[data-action=user]')")?;
    c.wait(r#"!testState.blocking && el('[data-relation$="/follow"]')?.dataset.method==='POST'"#)?;

    for (width, height) in [(1440, 900), (320, 720), (390, 844)] {
        c.resize(width, height)?;
        c.wait("el('.comment-avatar').textContent==='SJ' && el('.comment-counts').textContent==='😮❤️😆6'")?;
        c.wait("el('#comments').scrollWidth<=el('#comments').clientWidth && el('.comment-menu').getBoundingClientRect().right<=el('#comments').getBoundingClientRect().right")?;
        c.eval("tap('.comment-reply')")?;
        c.wait("!el('#reply-15').hidden && document.activeElement===el('#reply-15 textarea') && el('.comment-reply').ariaExpanded==='true'")?;
        c.eval("el('#reply-15 textarea').value='draft';tap('[data-cancel-reply]')")?;
        c.wait("el('#reply-15').hidden && !el('#reply-15 textarea').value && document.activeElement===el('.comment-reply')")?;
        c.eval("tap('.comment-reply');keys('#reply-15 textarea','Escape')")?;
        c.wait("el('#reply-15').hidden && el('.comment-reply').ariaExpanded==='false'")?;
    }
    c.eval("el('.comment-react').scrollIntoView({block:'center'});tap('.comment-react');tap('[data-reaction=haha]')")?;
    c.wait(
        "el('.comment-react').ariaPressed==='true' && el('.comment-counts').textContent==='😆2'",
    )?;
    c.eval("tap('.comment-react');tap('[data-reaction=haha]')")?;
    c.wait("el('.comment-react').ariaPressed==='false' && !el('.comment-counts').textContent")?;
    assert_eq!(
        c.eval("testState.writes.at(-1)[1]")?,
        json!({"reaction":null})
    );
    c.eval("tap('.comment-menu');tap('[data-action=report]');tap('[data-action=spam]')")?;
    c.wait("!!el('#pin-actions [role=status].success')")?;
    assert_eq!(
        c.eval("testState.writes.at(-1)[1]")?,
        json!({"reason":"spam"})
    );
    c.eval("keys('#pin-actions','Escape');tap('.comment-menu');tap('[data-action=remove]');tap('[data-action=confirm]')")?;
    c.wait("!el('#comment-15') && !!el('#comments>ul>li>#comment-16')")?;

    c.eval("tap('.reader-grid button');el('.reader-viewer select').value='sad';tap('.reader-viewer form button')")?;
    c.wait(
        "el('.photo-counts').textContent.includes('3') && !el('.reader-viewer select').disabled",
    )?;
    c.eval(
        "testState.bad=true;el('.reader-viewer select').value='';tap('.reader-viewer form button')",
    )?;
    c.wait("el('.reader-viewer select').value==='sad' && el('.reader-viewer form [role=status]').textContent==='Try again'")?;
    c.eval("el('.reader-viewer select').value='';tap('.reader-viewer form button')")?;
    c.wait("!el('.photo-counts').textContent && el('.reader-viewer').open")?;
    c.eval("tap('.photo-flag');keys('[data-reason=wrong]','ArrowDown')")?;
    c.wait("document.activeElement.dataset.reason==='private'")?;
    c.eval("tap('[data-reason=private]')")?;
    c.wait("!el('.photo-flag') && el('.reader-viewer').textContent.includes('Flagged')")?;
    assert_eq!(
        c.eval("testState.writes.at(-1)")?,
        json!(["POST /api/pins/42/photos/5/flag",{"reason":"private"}])
    );
    assert_eq!(c.eval("testState.unexpected")?, json!([]));
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    Ok(())
}

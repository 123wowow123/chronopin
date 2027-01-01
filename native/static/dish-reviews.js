'use strict';
// A long menu shares one dialog. Only a selected dish fetches its reviews.
(()=>{
  const dialog=document.querySelector('#dish-reviews');
  if(!dialog)return;
  const pinFor=dish=>dish.closest('[data-restaurant-pin]')?.dataset.restaurantPin||dialog.dataset.pin;
  const dishes=[...document.querySelectorAll('[data-rate-dish]')];
  let menu=[];
  const t=key=>window.cpLabel?.(key)||key;
  const q=selector=>dialog.querySelector(selector);
  const title=q('h2'),score=q('[data-dish-score]'),gallery=q('[data-dish-gallery]');
  const editor=q('[data-review-reader]'),list=q('[data-review-list]');
  const template=q('[data-dish-editor]'), external=q('[data-external-reviews]');
  const close=q('[data-close-dish]'),steps=[...dialog.querySelectorAll('[data-step]')];
  const slides=q('.dish-image-controls');
  const ratings=JSON.parse(document.querySelector('[data-rating-summary]')?.dataset.ratingSummary||'{}');
  let current,release,request,busy=false;
  function rate(dish,summary){
    const count=Number(summary?.count)||0;
    const estimates=Array.from(dish.parentElement.querySelectorAll('[data-estimate]'),e=>Number(e.dataset.estimate));
    const score=dish.querySelector('span');
    const name=dish.dataset.rateDish;
    if(!count&&!estimates.length) {
      score.textContent='☆';
      dish.title='Check reviews for '+name;
    }else{
      const sum=estimates.reduce((a,b)=>a+b,0)+(count?Number(summary.average)*count:0);
      const avg=(sum/(count+estimates.length)).toFixed(1);
      score.textContent=(count?'★ ':'☆ ')+(estimates.length?'≈ ':'')+avg+'/5';
      const label=estimates.length?
        'Approximate rating including '+estimates.length+' estimates from external review text and '+count+' reader ratings':
        t('{average} from {count} reader reviews').replace('{average}',avg).replace('{count}',count);
      dish.title=name+' · '+label;
    }
    dish.setAttribute('aria-label',dish.title);
  }
  function index(){
    return Math.round(Math.abs(gallery.scrollLeft)/(gallery.clientWidth+8))||0;
  }
  function page(){
    const value=(index()+1)+' / '+gallery.childElementCount;
    slides.querySelector('[role=status]').textContent=value;
  }
  function slide(delta){
    const n=gallery.childElementCount;
    if(n<2)return;
    const i=(index()+n+delta)%n;
    gallery.scrollTo({left:gallery.children[i].offsetLeft-gallery.children[0].offsetLeft,behavior:'instant'});
    page();
  }
  for(const b of slides.querySelectorAll('button')) {
    b.setAttribute('aria-label',t(b.getAttribute('aria-label')));
    b.onclick=()=>slide(Number(b.dataset.slide));
  }
  gallery.onscroll=page;
  gallery.onkeydown=e=>{
    if(!['ArrowLeft','ArrowRight'].includes(e.key))return;
    e.preventDefault();
    e.stopPropagation();
    slide(e.key==='ArrowLeft'?-1:1);
  };
  function element(tag,text,parent){
    const node=document.createElement(tag);
    if(text!=null)node.textContent=text;
    parent.append(node);
    return node;
  }
  function photo(node,pic,description){
    const name=pic.blobName;
    if(!dialog.dataset.images||!/^user-photo-[\w.-]+$/.test(name))return;
    const url=dialog.dataset.images+encodeURIComponent(name.slice('user-photo-'.length));
    let holder=node;
    if(node.classList.contains('review-photos')){
      holder=element('a',null,node);
      holder.href=url;
      holder.target='_blank';
      holder.rel='noopener noreferrer';
      holder.onclick=event=>{
        if(event.button||event.metaKey||event.ctrlKey||event.shiftKey||event.altKey)return;
        if(window.cpShowReviewPhoto?.(holder.href))event.preventDefault();
      };
    }
    const img=element('img',null,holder);
    img.loading='lazy';
    img.src=url;
    img.alt=pic.caption||description;
  }
  function lock(value){
    busy=value;
    dialog.setAttribute('aria-busy',String(busy));
    for(const b of steps)b.disabled=busy;
    close.disabled=busy;
    editor.inert=busy;
  }
  function editorFor(url,mine){
    if(!template)return;
    const form=template.content.firstElementChild.cloneNode(true);
    const submit=form.querySelector('[type=submit]');
    const remove=form.querySelector('[data-remove-review]');
    const status=form.querySelector('[role=status]');
    form.elements.stars.value=mine?.stars||'';
    form.elements.comment.value=mine?.comment||'';
    form.elements.comment.placeholder=t('What did you think?');
    for(const label of form.querySelectorAll('label'))label.firstChild.data=t(label.firstChild.data);
    remove.hidden=!mine;
    remove.textContent=t('Remove my review');
    submit.textContent=t(mine?'Update review':'Post review');
    for(const pic of mine?.photos||[]){
      const box=element('div',null,form.querySelector('.review-attachments'));
      box.dataset.attached=pic.id;
      photo(box,pic,current.dataset.rateDish);
      const x=element('button','×',box);
      x.type='button';
      x.setAttribute('aria-label',t('Remove photo'));
    }
    editor.replaceChildren(form);
    release=window.cpReviewAttachments(form);
    async function save(method){
      if(busy)return;
      lock(true);
      status.textContent=t('Saving…');
      try{
        const response=await fetch(url,{
          method,mode:'same-origin',redirect:'error',
          body:method==='PUT'?new FormData(form):undefined
        });
        if(!response.ok)throw Error(response.status);
      }catch(error){
        status.textContent=error.message==='413'?cpPhotoFiles.dimensions():t('The review could not be saved. Please try again.');
        lock(false);
        return;
      }
      lock(false);
      close.focus({preventScroll:true});
      load(current);
    }
    form.onsubmit=e=>{e.preventDefault();save('PUT')};
    remove.onclick=()=>save('DELETE');
  }
  function render(url,result){
    const {summary,reviews}=result;
    const count=Number(summary.count);
    const average=Number(summary.average).toFixed(1);
    score.textContent=count?t(count===1?'{average} from {count} review':'{average} from {count} reviews')
      .replace('{average}',average).replace('{count}',count):t('No reviews yet. Be the first to rate it.');
    if(count)window.cpReviewScore?.(score,Number(average));
    for(const dish of dishes)if(pinFor(dish)===pinFor(current)&&dish.dataset.rateDish===current.dataset.rateDish){
      rate(dish,summary);
    }
    editorFor(url,reviews.find(review=>review.mine));
    for(const review of reviews){
      const article=element('article',null,list);
      const byline=element('div',null,article);
      byline.className='review-byline';
      element('strong',review.mine?t('Your review'):review.userName,byline);
      const stars=element('span','★'.repeat(Math.min(5,Number(review.stars)||0)),byline);
      stars.className='review-stars';
      stars.setAttribute('aria-label',review.stars+'/5');
      const date=new Date(review.utcUpdatedDateTime);
      if(Number.isFinite(date.getTime())){
        element('time',date.toLocaleDateString(document.documentElement.lang||'en'),byline).dateTime=date.toISOString();
      }
      if(review.comment)element('p',review.comment,article);
      if(review.photos?.length){
        const pictures=element('div',null,article);
        pictures.className='review-photos';
        for(const pic of review.photos)photo(pictures,pic,review.userName);
        if(review.photos.some(pic=>pic.hidden))element('small',t('Hidden after flags and under review. Only you can see it.'),article);
      }
    }
  }
  async function load(dish){
    if(busy)return;
    current=dish;
    const pin=pinFor(dish);
    menu=dishes.filter(other=>pinFor(other)===pin);
    for(const step of steps)step.hidden=menu.length<2;
    request?.abort();
    release?.();
    release=null;
    const controller=request=new AbortController();
    const name=dish.dataset.rateDish;
    title.textContent=name;
    score.textContent=t('Loading…');
    editor.replaceChildren();
    list.replaceChildren();
    gallery.replaceChildren();
    for(const image of dish.parentElement.querySelectorAll('template[data-dish-photo]')){
      gallery.append(image.content.cloneNode(true));
    }
    gallery.hidden=!gallery.childElementCount;
    slides.hidden=gallery.childElementCount<2;
    gallery.tabIndex=slides.hidden?-1:0;
    external.replaceChildren();
    const sources=dish.parentElement.querySelector('details');
    element('h3',t('External reviews'),external);
    if(!sources)element('p',t('No external reviews yet.'),external);
    if(sources){
      for(const source of sources.querySelectorAll('small'))external.append(source.cloneNode(true));
    }
    if(!dialog.open)dialog.showModal();
    dialog.scrollTop=0;
    gallery.scrollLeft=0;
    if(!slides.hidden)page();
    if(!/^[1-9]\d*$/.test(pin)){score.textContent=t('Reviews are unavailable.');return;}
    const url='/api/pins/'+pin+'/reviews?item='+encodeURIComponent(name);
    try{
      const response=await fetch(url,{mode:'same-origin',cache:'no-store',redirect:'error',signal:controller.signal});
      if(!response.ok)throw Error();
      const result=await response.json();
      if(!controller.signal.aborted)render(url,result);
    }catch{
      if(controller.signal.aborted)return;
      score.textContent=t('Reviews are unavailable.');
      const retry=element('button',t('Try again'),editor);
      retry.onclick=()=>load(current);
    }
  }
  function step(n){
    const index=menu.indexOf(current);
    load(menu[(index+n+menu.length)%menu.length]);
  }
  for(const dish of dishes){
    const template=dish.parentElement.querySelector('template[data-dish-photo]');
    const img=template?.content.querySelector('img');
    if(img){
      const thumb=img.cloneNode();
      thumb.className='dish-thumb';
      thumb.alt='';
      thumb.width=thumb.height=48;
      thumb.addEventListener('error',()=>thumb.remove(),{once:true});
      dish.prepend(thumb);
    }
    rate(dish,ratings[dish.dataset.rateDish]);
    dish.onclick=()=>load(dish);
  }
  for(const b of steps){
    b.onclick=()=>step(Number(b.dataset.step));
  }
  close.onclick=()=>dialog.close();
  dialog.addEventListener('click',e=>{if(e.target===dialog&&!busy)dialog.close()});
  dialog.addEventListener('cancel',e=>{if(busy)e.preventDefault()});
  dialog.addEventListener('close',()=>{request?.abort();release?.();release=null});
  dialog.addEventListener('keydown',e=>{
    if(menu.length<2||e.target.closest('form,[data-dish-gallery]')||!['ArrowLeft','ArrowRight'].includes(e.key))return;
    e.preventDefault();
    step(e.key==='ArrowLeft'?-1:1);
  });
})();

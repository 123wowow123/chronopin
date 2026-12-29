(()=>{
  const origin=new URL(document.currentScript.src).origin;
  for(const mount of document.querySelectorAll('.chronopin-embed[data-pin]')){
    if(mount.dataset.loaded||!/^\d+$/.test(mount.dataset.pin))continue;
    const src=new URL('/embed/pin/'+mount.dataset.pin,origin);
    for(const name of ['view','theme','lang'])if(mount.dataset[name])src.searchParams.set(name,mount.dataset[name]);
    const frame=document.createElement('iframe');
    frame.title='Chronopin';
    frame.src=src.href;
    frame.loading='lazy';
    frame.style.cssText='width:100%;max-width:520px;border:0;display:block';
    frame.height=mount.dataset.view==='thread'?'420':'190';
    window.addEventListener('message',event=>{
      if(event.source!==frame.contentWindow||event.origin!==origin)return;
      const height=event.data?.chronopinHeight;
      if(Number.isInteger(height)&&height>=90&&height<=1600)frame.height=height;
    });
    mount.dataset.loaded='1';
    mount.prepend(frame);
  }
})();

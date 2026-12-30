// This hook runs only on a disposable loopback site. Suppress a reply after
// the server has processed a write, then exercise the normal retry controls.
(()=>{
  window.q=s=>document.querySelector(s);
  window.tap=s=>q(s).click();
  window.dropNext=()=>{
    const real=window.fetch;
    window.lost=0;
    window.fetch=async(url,opts)=>{
      if(!['PUT','POST'].includes(opts?.method))return real(url,opts);
      window.fetch=real;
      const response=await real(url,opts);
      await response.arrayBuffer();
      window.lost=response.status;
      throw new TypeError('Connection interrupted after commit');
    };
  };
  function attach(input,file){
    const dt=new DataTransfer();
    dt.items.add(file);
    input.files=dt.files;
    input.dispatchEvent(new Event('change'));
  }
  window.camera=async heic=>{
    if(heic){
      // Some desktop file pickers supply no MIME for camera photos.
      attach(q('#reader-files'),new File([Uint8Array.from(heic)],'camera.HEIC'));
      return;
    }
    // EXIF orientation 6 turns the red left half into the top half.
    const cv=document.createElement('canvas');
    cv.width=2304;cv.height=1152;
    const ctx=cv.getContext('2d');
    ctx.fillStyle='#ff0000';ctx.fillRect(0,0,1152,1152);
    ctx.fillStyle='#0000ff';ctx.fillRect(1152,0,1152,1152);
    const jpeg=await new Promise(resolve=>cv.toBlob(resolve,'image/jpeg'));
    const exif=Uint8Array.of(255,225,0,34,69,120,105,102,0,0,73,73,42,0,8,0,0,0,1,0,18,1,3,0,1,0,0,0,6,0,0,0,0,0,0,0);
    attach(q('#reader-files'),new File([jpeg.slice(0,2),exif,jpeg.slice(2)],'orientation.jpg',{type:'image/jpeg'}));
  };
  window.reviewForm=()=>q('#dish-reviews[open] form')||q('#reviews [data-request=review]');
  window.startReview=(comment,stars)=>{
    const form=reviewForm();
    form.elements.comment.value=comment;
    form.querySelector('.photo-stars button:nth-child('+stars+')').click();
    const cv=document.createElement('canvas');
    cv.width=160;cv.height=100;
    const ctx=cv.getContext('2d');
    ctx.fillStyle='#285c55';ctx.fillRect(0,0,160,100);
    ctx.fillStyle='white';ctx.fillText(comment,30,60);
    const bytes=Uint8Array.from(atob(cv.toDataURL().split(',')[1]),c=>c.charCodeAt(0));
    attach(form.elements.photos,new File([bytes],'tested.png',{type:'image/png'}));
  };
  window.submitReview=()=>reviewForm().requestSubmit();
})();

(()=>{
  const clock=document.querySelector('[data-countdown]');
  if(clock){
    const target=Date.parse(clock.dataset.countdown);
    function update(){
      let seconds=Math.floor(Math.abs(target-Date.now())/1000);
      const days=Math.floor(seconds/86400);
      const h=Math.floor(seconds/3600)%24,m=Math.floor(seconds/60)%60,s=seconds%60;
      clock.textContent=(days?days+'d ':'')+[h,m,s].map(v=>String(v).padStart(2,'0')).join(':')+(target>Date.now()?' left':' ago');
    }
    if(Number.isFinite(target)){update();setInterval(update,1000);}
  }
  if(window.parent!==window&&'ResizeObserver' in window){
    new ResizeObserver(()=>window.parent.postMessage({chronopinHeight:Math.ceil(document.body.getBoundingClientRect().height)},'*')).observe(document.body);
  }
})();

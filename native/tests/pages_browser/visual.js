(async()=>{
  const style=document.createElement('style');
  style.textContent='*,*::before,*::after{animation:none!important;transition:none!important;caret-color:transparent!important}';
  document.head.append(style);
  // Normalize the wall clock and group the seeded rows consistently around midnight.
  const feed=document.querySelector('.notice-feed');
  if(feed){
    const rows=[...feed.querySelectorAll('.notice-rows > .notice')];
    const groups=feed.querySelectorAll('.notice-section');
    const first=groups[0];
    if(!rows.length || !first)throw Error('No notification fixture');
    first.querySelector('.notice-rows').replaceChildren(...rows);
    for(const group of [...groups].slice(1))group.remove();
    first.querySelector('time').textContent='Today';
    for(const time of feed.querySelectorAll('time[data-ago]'))time.textContent='1 hr. ago';
    document.querySelectorAll('.notice-day time').forEach((el,i)=>el.textContent=['Today','Yesterday','Jan 8','Jan 7'][i]);
  }
  window.scrollTo(0,0);
  await document.fonts.ready;
  await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
  return true;
})()
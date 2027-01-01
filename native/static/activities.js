;(() => {
  const form = document.querySelector('.activity-controls');
  if (!form) return;
  // Keep actual links and forms so filters can be shared, bookmarked and
  // paged through without sending a search request on every keystroke.
  for (const select of form.querySelectorAll('select')) {
    select.addEventListener('change', () => form.requestSubmit());
  }
  const input = form.querySelector('input[type=search]');
  input.addEventListener('search', () => {
    if (!input.value && new URLSearchParams(location.search).get('q')) form.requestSubmit();
  });
  for(const tabs of document.querySelectorAll('.activity-tabs,.activity-cities')){
    const active=tabs.querySelector('[aria-current]');
    if(active&&tabs.scrollWidth>tabs.clientWidth){
      tabs.scrollLeft+=active.getBoundingClientRect().left-tabs.getBoundingClientRect().left-(tabs.clientWidth-active.offsetWidth)/2;
    }
  }
  for (const a of document.querySelectorAll('.activities .catalog-grid+nav a')) a.hash='activities';
})();

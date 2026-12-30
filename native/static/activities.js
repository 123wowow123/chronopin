;(() => {
  const form = document.querySelector('.activity-controls');
  if (!form) return;
  // Keep actual links and forms so filters can be shared, bookmarked and
  // paged through without sending a search request on every keystroke.
  form.classList.add('enhanced');
  for (const select of form.querySelectorAll('select')) {
    select.addEventListener('change', () => form.requestSubmit());
  }
  const input = form.querySelector('input[type=search]');
  input.addEventListener('search', () => {
    if (!input.value && new URLSearchParams(location.search).get('q')) form.requestSubmit();
  });
  const tabs = document.querySelector('.activity-tabs');
  const selected = tabs?.querySelector('[aria-current]');
  if (selected && selected.offsetLeft + selected.offsetWidth > tabs.clientWidth) {
    tabs.scrollLeft = selected.offsetLeft - tabs.offsetLeft - 12;
  }
  for (const a of document.querySelectorAll('.activities .catalog-grid+nav a')) a.hash='activities';
})();

(() => {
  const root = document.querySelector('.directory[data-directory]');
  if (!root) return;
  const form = root.querySelector('.filter');
  const search = form.elements.q;
  const results = root.querySelector('[data-directory-results]');
  const checkImages = () => results.querySelectorAll('img').forEach(image => {
    if (image.complete && !image.naturalWidth) image.remove();
  });
  root.addEventListener('error', event => {
    if (event.target.matches('img')) event.target.remove();
  }, true);
  checkImages();
  if (!window.AbortController || !window.fetch) return;
  root.dataset.enhanced = '';
  let timer, request;
  function cancel() {
    clearTimeout(timer);
    request?.abort();
    results.removeAttribute('aria-busy');
  }
  function schedule(event) {
    cancel();
    if (event.isComposing) return;
    timer = setTimeout(async () => {
      const url = new URL(location.pathname, location.origin);
      if (search.value.trim()) url.searchParams.set('q', search.value.trim());
      request = new AbortController();
      const {signal} = request;
      results.setAttribute('aria-busy', 'true');
      try {
        const response = await fetch(url, {signal});
        if (!response.ok || response.redirected) throw new Error();
        const page = new DOMParser().parseFromString(await response.text(), 'text/html');
        const next = page.querySelector('[data-directory-results]');
        if (!next) throw new Error();
        if (signal.aborted) return;
        history.replaceState(history.state, '', url);
        results.replaceChildren(...next.childNodes);
        checkImages();
        root.dataset.enhanced = '';
      } catch {
        if (!signal.aborted) delete root.dataset.enhanced;
      } finally {
        if (!signal.aborted) results.removeAttribute('aria-busy');
      }
    }, 220);
  }
  form.addEventListener('submit', cancel);
  search.addEventListener('input', schedule);
  search.addEventListener('compositionend', schedule);
  window.addEventListener('pagehide', cancel);
})();

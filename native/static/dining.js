(() => {
  const page = document.querySelector('.dining');
  if (!page) return;
  for (const active of page.querySelectorAll('nav [aria-current="page"]')) {
    const strip = active.parentElement;
    if (strip.scrollWidth > strip.clientWidth) {
      const gap = active.offsetLeft + active.offsetWidth - strip.clientWidth;
      if (gap > 0) strip.scrollLeft = gap + 16;
    }
  }
  const area = page.querySelector('.dining-area');
  if (area?.requestSubmit) {
    area.dataset.enhanced = '';
    area.querySelector('select').addEventListener('change', () => area.requestSubmit());
  }
  // Only request coordinates when the reader selects distance ordering.
  const distance = page.querySelector('.dining-sort a[href*="sort=distance"]');
  if (distance && navigator.geolocation) {
    distance.addEventListener('click', event => {
      if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
      const url = new URL(distance.href);
      if (url.searchParams.has('lat') && url.searchParams.has('lon')) return;
      event.preventDefault();
      distance.setAttribute('aria-busy','true');
      navigator.geolocation.getCurrentPosition(position => {
        url.searchParams.set('lat', position.coords.latitude.toFixed(2));
        url.searchParams.set('lon', position.coords.longitude.toFixed(2));
        location.assign(url);
      }, () => {
        distance.removeAttribute('aria-busy');
        let message = page.querySelector('[data-distance-status]');
        if (!message) {
          message = document.createElement('p');
          message.dataset.distanceStatus = '';
          message.setAttribute('role', 'status');
          distance.closest('nav').after(message);
        }
        message.textContent = 'Location unavailable. Choose another sort or allow location access.';
      }, { timeout: 8000, maximumAge: 300000 });
    });
  }
})();

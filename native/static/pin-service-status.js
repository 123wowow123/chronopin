;(() => {
  const target = document.querySelector('[data-service-status]');
  if (!target) return;
  const id = target.dataset.serviceStatus;
  if (!/^[1-9]\d*$/.test(id)) return;
  let pending = false, visible = false, timer, until = 0;
  async function check() {
    if (pending || !visible || document.hidden || Date.now() < until) return;
    target.hidden = true;
    pending = true;
    try {
      const response = await fetch('/pin-service-status/' + id, {
        mode: 'same-origin', redirect: 'error', cache: 'no-store'
      });
      if (!response.ok) return;
      const template = document.createElement('template');
      template.innerHTML = await response.text();
      const report = template.content.querySelector('.service-status[data-expires]');
      const expires = Number(report?.dataset.expires);
      if (!report || !Number.isFinite(expires) || expires <= Date.now()) return;
      until = expires;
      target.replaceChildren(report);
      target.hidden = false;
      clearTimeout(timer);
      timer = setTimeout(() => {
        target.hidden = true;
        check();
      }, Math.max(1000, until - Date.now()));
    } catch { /* An unavailable status should leave no placeholder. */ }
    finally { pending = false; }
  }
  document.addEventListener('visibilitychange', check);
  window.addEventListener('pageshow', check);
  if ('IntersectionObserver' in window) {
    new IntersectionObserver(([entry]) => {
      visible = entry.isIntersecting;
      check();
    }, {rootMargin:'240px'}).observe(target.parentElement);
  } else { visible = true; check(); }
})();

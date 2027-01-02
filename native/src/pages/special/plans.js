// Only same-origin Rust endpoints may open a hosted Stripe session.
(() => {
  const allowed = /^\/api\/(?:billing(?:\/heavy)?|premium|bundle)\/(checkout|portal)$/;
  for (const root of document.querySelectorAll('[data-billing]')) {
    const status = root.querySelector('[role=status]');
    const buttons = [...root.querySelectorAll('button[data-bill]:enabled')];
    function reset() {
      root.removeAttribute('aria-busy');
      for (const button of buttons) button.disabled = false;
    }
    addEventListener('pageshow', event => {
      if (event.persisted) {reset(); status.textContent = '';}
    });
    root.addEventListener('click', async event => {
      const button = event.target.closest('button[data-bill]');
      if (!button || button.disabled || !buttons.includes(button) || root.hasAttribute('aria-busy')) return;
      const path = button.dataset.bill;
      const match = allowed.exec(path);
      if (!match) return;
      const option = button.dataset.option;
      const data = {};
      if (path === '/api/billing/heavy/checkout') data.plan = option.split('-')[0];
      if (option.endsWith('cny')) data.currency = 'cny';
      if (option.endsWith('wechat')) data.method = 'wechat';
      root.setAttribute('aria-busy','true');
      for (const node of buttons) node.disabled = true;
      status.textContent = status.dataset.opening;
      try {
        const response = await fetch(path,{method:'POST',headers:{'Content-Type':'application/json'},
          credentials:'same-origin', redirect:'error', body:JSON.stringify(data),signal:AbortSignal.timeout(20000)});
        if (response.status === 401) {
          location.assign('/login?redirect='+encodeURIComponent(location.pathname+(location.search||'')+(location.hash||'')));
          return;
        }
        if (!response.ok) throw new Error('Billing unavailable');
        const url = new URL((await response.json()).url);
        const origin = match[1] === 'portal' ? 'https://billing.stripe.com' : 'https://checkout.stripe.com';
        if (url.origin !== origin || url.username || url.password) throw new Error('Invalid billing link');
        location.assign(url.href);
      } catch {
        reset();
        status.textContent = status.dataset.failed;
        button.focus({preventScroll:true});
      }
    });
  }
})();

// Public report example has no billing controls or tracking requests.
for (const chart of document.querySelectorAll('.ad-days')) {
  const legend = chart.nextElementSibling;
  const select = event => {
    const button = event.target.closest('button');
    if (!button) return;
    chart.querySelector('[aria-pressed=true]')?.setAttribute('aria-pressed','false');
    button.setAttribute('aria-pressed','true');
    legend.textContent = button.getAttribute('aria-label');
  };
  for (const button of chart.querySelectorAll('button')) button.setAttribute('aria-pressed','false');
  for (const type of ['pointerover','focusin','click']) chart.addEventListener(type, select);
}

// The quote is illustrative. The checkout endpoint calculates the amount again.
for (const form of document.querySelectorAll('.ad-quote')) {
  const views = form.elements.views;
  const cost = form.querySelector('output');
  function update() {
    cost.textContent = views.validity.valid
      ? '$'+(views.valueAsNumber / 1000 * 1.75).toFixed(2)+' once'
      : 'Check view count';
  }
  views.addEventListener('input', update);
  addEventListener('pageshow', update);
  update();
}

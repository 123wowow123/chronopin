;(() => {
  for (const chart of document.querySelectorAll('.rubric-chart')) {
    const label = chart.querySelector('.rubric-score');
    const axes = [...chart.querySelectorAll('[data-axis]')];
    const points = axes.filter(axis => axis.hasAttribute('data-score'));
    let focused, hovered;
    const paint = () => {
      const index = hovered ?? focused;
      const point = points[index];
      for (const axis of axes) axis.classList.toggle('is-active', axis.dataset.axis === index);
      label.replaceChildren();
      if (!point) return;
      const [score, max] = point.dataset.score.split('/');
      const number = document.createElement('b');
      number.textContent = score;
      label.append(number, max ? '/' + max : '', document.createElement('br'), point.dataset.label);
    };
    const target = event => event.target.closest('[data-axis]')?.dataset.axis;
    chart.addEventListener('pointermove', event => {
      if (event.pointerType === 'touch' || hovered === target(event)) return;
      hovered = target(event);
      paint();
    });
    chart.addEventListener('pointerleave', () => { hovered = undefined; paint(); });
    chart.addEventListener('click', event => { focused = target(event); paint(); });
    chart.addEventListener('focusin', event => { focused = target(event); paint(); });
    chart.addEventListener('focusout', () => { focused = undefined; paint(); });
  }
  const locale = document.documentElement.lang || 'en';
  const number = new Intl.NumberFormat(locale, {maximumFractionDigits: 3});
  const money = new Intl.NumberFormat(locale, {maximumFractionDigits: 2});
  for (const value of document.querySelectorAll('.perf-bars [data-amount]')) {
    const n = Number(value.dataset.amount);
    value.textContent = value.dataset.money === 'true' ? '$' + money.format(n) : number.format(n);
  }
})();

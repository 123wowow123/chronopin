'use strict';
for (const form of document.querySelectorAll('[data-store-settings]')) {
  const group = form.querySelector('fieldset');
  const save = form.querySelector('button');
  const status = form.querySelector('[role=status]');
  const inputs = [...form.querySelectorAll('input')];
  let saved = JSON.parse(form.dataset.saved);
  const names = typeof Intl.DisplayNames === 'function' ? new Intl.DisplayNames('en', {type:'region'}) : null;
  for (const input of inputs) {
    if (names) input.labels[0].querySelector('span').textContent = names.of(input.name);
  }
  function refresh() {
    let changed = false;
    for (const input of inputs) {
      const id = saved[input.name] || '';
      const row = input.closest('tr');
      const count = Number(row.dataset.ads);
      const shared = row.dataset.global === 'true';
      const note = row.querySelector('[data-store-status]');
      const ads = count + (count === 1 ? ' program ad' : ' program ads');
      const active = count > 0 && (shared || !!id);
      note.classList.toggle('serving', active);
      if (active) note.textContent = ads + (shared ? ' + products' : '') + (id ? ' · own ID' : ' · US ID');
      else if (count) note.textContent = ads + ' ready, needs an ID';
      else if (shared) note.textContent = 'US ads shown';
      else note.textContent = id ? 'ID set, no ads yet' : 'No ID or ads';
      changed ||= id !== input.value.trim();
    }
    save.disabled = !changed;
  }
  form.addEventListener('input', () => {
    status.textContent = '';
    refresh();
  });
  form.addEventListener('submit', async event => {
    event.preventDefault();
    if (save.disabled || group.disabled) return;
    const draft = {...saved};
    for (const input of inputs) draft[input.name] = input.value.trim();
    group.disabled = true;
    status.textContent = 'Saving…';
    try {
      const response = await fetch('/api/admin/amazon-tags', {
        method:'PUT', mode:'same-origin', headers:{'Content-Type':'application/json'},
        body:JSON.stringify(draft), signal:AbortSignal.timeout(20000)
      });
      if (!response.ok) throw Error();
      const next = await response.json();
      if (!next || typeof next !== 'object' || Array.isArray(next)) throw Error();
      saved = next;
      for (const input of inputs) input.value = saved[input.name] || '';
      status.textContent = 'Saved. The new IDs will appear in ads shortly.';
    } catch {
      status.textContent = 'Could not save the tracking IDs. Check your entries and try again.';
    } finally {
      group.disabled = false;
      refresh();
    }
  });
  refresh();
  group.disabled = false;
}

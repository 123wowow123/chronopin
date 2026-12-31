// An accepted pair can change the whole group, its ranking, and the pin thread.
// Refresh from the authoritative page so indirect links are never guessed here.
;(() => {
  const section = document.querySelector('[data-duplicates]');
  if (!section) return;
  const pin = section.dataset.duplicates;
  const buttons = section.querySelectorAll('button[data-decision]');
  const alert = section.querySelector('[role=alert]');
  for (const button of buttons) button.hidden = false;
  section.addEventListener('click', async event => {
    const button = event.target.closest('button[data-decision]');
    if (!button || button.disabled) return;
    const row = button.closest('[data-other]');
    const other = row.dataset.other;
    const status = button.dataset.decision;
    if (![pin, other].every(id => /^[1-9]\d*$/.test(id))) return;
    alert.hidden = true;
    row.setAttribute('aria-busy', 'true');
    for (const b of buttons) b.disabled = true;
    try {
      const response = await fetch('/api/pins/' + pin + '/duplicates/' + other, {
        method: 'PUT', mode: 'same-origin', redirect: 'error',
        headers: {'Content-Type':'application/json'}, body: JSON.stringify({status})
      });
      if (!response.ok) throw new Error();
      location.reload();
    } catch {
      row.removeAttribute('aria-busy');
      for (const b of buttons) b.disabled = false;
      alert.textContent = section.dataset.saveFailed;
      alert.hidden = false;
    }
  });
})();

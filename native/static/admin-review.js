'use strict';
// Only expose specific, server-rendered review commands. Actions are never
// derived from the location or returned by a response.
for (const row of document.querySelectorAll('[data-review-row]')) {
  const controls = row.querySelectorAll('button[data-admin-action]');
  const status = row.querySelector('[role=status]');
  for (const button of controls) {
    const target = button.dataset.adminAction;
    if (!/^\/api\/(?:admin\/(?:comment|message|photo)-reports|pins\/[1-9]\d*\/(?:comment|photos)|users)\/[1-9]\d*$/.test(target)) continue;
    button.disabled = false;
    button.addEventListener('click', async () => {
      if (button.disabled || !confirm(button.dataset.confirm)) return;
      for (const control of controls) control.disabled = true;
      status.textContent = 'Saving…';
      try {
        const result = await fetch(target, {method:'DELETE', mode:'same-origin', redirect:'error'});
        if (!result.ok) throw Error();
        status.textContent = 'Saved.';
        // Refresh counts, ordering and pagination together from the new snapshot.
        location.reload();
      } catch {
        status.textContent = 'Unable to save changes. Refresh or try again.';
        for (const control of controls) control.disabled = false;
        button.focus();
      }
    });
  }
}

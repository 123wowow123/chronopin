(() => {
  const thread = document.getElementById('conversation');
  const form = document.getElementById('compose');
  const output = thread.querySelector('output');
  const url = '/api/messages/' + thread.dataset.user;
  const latest = '/messages?with=' + thread.dataset.user;
  async function update(button, path, method, data) {
    button.disabled = true;
    try {
      const res = await fetch(url + path, {
        method, headers: {'content-type':'application/json'}, body: JSON.stringify(data)
      });
      if (!res.ok) {
        const error = await res.json().catch(() => ({}));
        output.textContent = error.message || 'Could not save. Please try again.';
        return;
      }
      if (path.endsWith('/report')) output.textContent = 'Report submitted.';
      else location.assign(latest);
    } catch {
      output.textContent = 'Check your connection and try again.';
    } finally {
      button.disabled = false;
    }
  }
  if (!new URLSearchParams(location.search).has('before')) {
    fetch(url + '/read', {method:'POST'}).catch(() => {});
  }
  form.addEventListener('submit', event => {
    event.preventDefault();
    const body = form.querySelector('textarea').value.trim();
    if (body) update(form.querySelector('button'), '', 'POST', {body});
  });
  thread.addEventListener('click', event => {
    const button = event.target.closest('button[data-action]');
    if (!button) return;
    const path = '/' + button.dataset.id;
    if (button.dataset.action === 'Unsend') {
      if (confirm('Remove this message for both people?')) update(button, path, 'DELETE');
    } else {
      const reason = prompt('Reason for reporting this message (spam, harassment, misleading, other)');
      if (!reason) return;
      if (!['spam','harassment','misleading','other'].includes(reason)) {
        output.textContent = 'Choose spam, harassment, misleading or other.';
        return;
      }
      update(button, path + '/report', 'POST', {reason});
    }
  });
})();

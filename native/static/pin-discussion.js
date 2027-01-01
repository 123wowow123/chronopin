;(() => {
  const section = document.querySelector('#comments');


  // Match the generated initials and palette used in the account menu.
  const colors = ['#fcc849,#fb7f91,#c4264c','#7dd3fc,#3b82f6,#312e81','#bef264,#10b981,#065f46',
    '#f9a8d4,#c084fc,#6d28d9','#fde68a,#fb923c,#b91c1c','#67e8f9,#818cf8,#7e22ce'];
  for (const avatar of document.querySelectorAll('#comments .comment-avatar,.pin-avatar')) {
    const name = avatar.dataset.name || avatar.closest('article').querySelector('.comment-byline').textContent;
    const words = name.match(/[A-Z]?[a-z\d]+|[A-Z]+(?![a-z])|\d+/g) || [];
    const initials = ((words[0]?.[0] || '') + (words.length > 1 ? words.at(-1)[0] : '')).toUpperCase();
    let hash = 0x811c9dc5;
    for (const c of name.replace(/^@+/,'').toLowerCase()) hash = Math.imul(hash ^ c.charCodeAt(0),0x01000193) >>> 0;
    avatar.style.setProperty('--avatar-colors',colors[hash % colors.length]);
    if (initials.length > 1) avatar.style.fontSize = '14.625px';
    avatar.prepend(initials);
    const image = avatar.querySelector('img');
    if (image) {
      image.addEventListener('error', () => image.remove(), { once:true });
      if (image.complete && !image.naturalWidth) image.remove();
    }
  }

  const author = document.querySelector('.pin-author');
  if (author) {
    const follow = author.querySelector('.pin-follow');
    const key = 'chronopin.follow-author';
    const page = location.pathname + location.search + location.hash;
    const id = author.dataset.authorId;
    document.addEventListener('cp-block', event => {
      if (event.detail.group === 'users' && String(event.detail.id) === id) {
        if (event.detail.blocked) author.querySelector('.pin-social')?.remove();
        else location.reload();
      }
    });
    // A guest can finish an explicit Follow after logging in. Only allow
    // the current author, same URL, same tab, and an unselected POST button.
    if (follow?.matches('a[data-follow-author]')) {
      follow.addEventListener('click', event => {
        if (!event.isTrusted || event.button || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
        try { sessionStorage.setItem(key, JSON.stringify({ page, id, time:Date.now() })); }
        catch { /* Session storage is optional. */ }
      });
    } else {
      try {
        const saved = sessionStorage.getItem(key);
        if (saved) {
          sessionStorage.removeItem(key);
          const pending = JSON.parse(saved), age = Date.now() - pending.time;
          if (pending.id === id && pending.page === page && age >= 0 && age < 900000 &&
              follow?.matches('button[data-method=POST][aria-pressed=false]')) follow.click();
        }
      } catch { /* Invalid or unavailable state requires another click. */ }
    }
  }

  if (!section) return;
  function editReply(article, open) {
    const trigger = article.querySelector('.comment-reply');
    const form = document.getElementById(trigger.getAttribute('aria-controls'));
    trigger.setAttribute('aria-expanded', String(open));
    form.hidden = !open;
    if (open) {
      form.querySelector('textarea').focus();
    } else {
      form.reset();
      form.querySelector('[role=status]').textContent = '';
      trigger.focus();
    }
  }
  section.addEventListener('click', event => {
    const control = event.target.closest('.comment-reply,[data-cancel-reply]');
    if (control) editReply(control.closest('article'), control.matches('.comment-reply'));
  });
  section.addEventListener('keydown', event => {
    const form = event.target.closest('form[id^="reply-"]');
    if (form && event.key === 'Escape') editReply(form.closest('article'), false);
  });
  for (const form of section.querySelectorAll('form[data-request=comment]')) {
    form.addEventListener('submit', event => {
      const text = form.querySelector('textarea');
      text.value = text.value.trim();
      if (!text.reportValidity()) {
        event.preventDefault();
        event.stopImmediatePropagation();
      }
    }, true);
  }
  if (location.hash === '#comments') section.querySelector(':scope > form textarea')?.focus({preventScroll:true});
})();

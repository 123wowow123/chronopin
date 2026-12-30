// Landing guides work as scrollable links and standard audio controls
// before enhancements. Start a provider player only on an explicit click.
;(() => {
  const guide = document.querySelector('.catalog');
  if (!guide) return;
  let playing, video;
  function stopVideo(restore = false) {
    if (!video) return;
    const {player, poster} = video;
    player.remove();
    video = null;
    if (restore) poster.focus({preventScroll:true});
  }
  function watch(gallery, poster) {
    const id = poster.dataset.clip;
    if (!/^[a-zA-Z0-9_-]{11}$/.test(id)) return;
    playing?.pause();
    stopVideo();
    const player = document.createElement('div');
    const frame = document.createElement('iframe');
    const close = document.createElement('button');
    const link = document.createElement('a');
    player.className = 'catalog-player';
    frame.src = 'https://www.youtube-nocookie.com/embed/' + id + '?autoplay=1&playsinline=1';
    frame.title = poster.getAttribute('aria-label');
    frame.referrerPolicy = 'strict-origin';
    frame.allow = 'autoplay; encrypted-media; fullscreen; picture-in-picture';
    frame.setAttribute('sandbox','allow-scripts allow-same-origin allow-presentation');
    frame.allowFullscreen = true;
    close.type = 'button';
    close.setAttribute('aria-label','Close player');
    close.textContent = '×';
    close.onclick = () => stopVideo(true);
    link.href = poster.href;
    link.target = '_blank';
    link.rel = 'noopener noreferrer';
    link.textContent = 'YouTube ↗';
    player.append(frame,link,close);
    gallery.append(player);
    video = {player, poster};
    close.focus({preventScroll:true});
  }

  function fallback(image) {
    if (image.dataset.original) {
      image.src = image.dataset.original;
      delete image.dataset.original;
    } else {
      const mark = document.createElement('span');
      mark.className = 'catalog-mark';
      mark.textContent = '✳';
      mark.setAttribute('aria-hidden','true');
      image.replaceWith(mark);
    }
  }
  guide.addEventListener('error', event => {
    if (event.target.matches('.catalog-track img')) fallback(event.target);
  },true);
  for (const image of guide.querySelectorAll('.catalog-track img')) {
    if (image.complete && !image.naturalWidth) fallback(image);
  }

  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const shelves = guide.querySelector('.product-browser .catalog-shelves');
  if (shelves) {
    const tabs = [...shelves.querySelectorAll('[data-shelf-link]')];
    const panels = guide.querySelectorAll('.product-browser > [data-shelf]');
    function reveal() {
      const active = shelves.querySelector('[aria-current]');
      if (!active) return;
      const tab = active.getBoundingClientRect(), nav = shelves.getBoundingClientRect();
      if (tab.left < nav.left || tab.right > nav.right) {
        shelves.scrollBy({left:(tab.left + tab.right - nav.left - nav.right) / 2,
          behavior:reduced.matches ? 'instant' : 'smooth'});
      }
    }
    function showShelf() {
      const key = new URLSearchParams(location.search).get('shelf');
      const active = tabs.find(t => t.dataset.shelfLink === key) || tabs[0];
      if (!active) return;
      for (const tab of tabs) {
        if (tab === active) tab.setAttribute('aria-current','location');
        else tab.removeAttribute('aria-current');
      }
      for (const panel of panels) {
        panel.hidden = panel.dataset.shelf !== active.dataset.shelfLink;
        if (panel.hidden && video && panel.contains(video.player)) stopVideo();
      }
      reveal();
    }
    shelves.addEventListener('click', event => {
      const tab = event.target.closest('[data-shelf-link]');
      if (!tab || event.defaultPrevented || event.button || event.metaKey ||
          event.ctrlKey || event.shiftKey || event.altKey) return;
      event.preventDefault();
      if (tab.hasAttribute('aria-current')) return;
      const url = new URL(location.href);
      url.searchParams.set('shelf', tab.dataset.shelfLink);
      url.searchParams.delete('page');
      url.hash = '';
      history.pushState(null,'',url);
      showShelf();
    });
    shelves.addEventListener('wheel', event => {
      if (event.ctrlKey || Math.abs(event.deltaX) >= Math.abs(event.deltaY)) return;
      const before = shelves.scrollLeft;
      shelves.scrollLeft += event.deltaY;
      if (before !== shelves.scrollLeft) event.preventDefault();
    },{passive:false});
    addEventListener('popstate',showShelf);
    addEventListener('resize',reveal);
    reveal();
  }
  for (const gallery of guide.querySelectorAll('.catalog-gallery')) {
    const track = gallery.querySelector('.catalog-track');
    const slides = Array.from(track.children);
    let dragged = false;
    track.addEventListener('click', event => {
      if (dragged && event.detail) {
        event.preventDefault();
        dragged = false;
        return;
      }
      const poster = event.target.closest('[data-clip]');
      if (poster && !event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey) {
        event.preventDefault();
        watch(gallery,poster);
      }
    });
    gallery.addEventListener('keydown', event => {
      if (event.key === 'Escape') stopVideo(true);
    });
    const controls = gallery.querySelector('.catalog-controls');
    if (!controls) continue;
    const dots = controls.querySelectorAll('[data-photo]');
    let index = 0, drag;
    function select(next) {
      index = next;
      dots.forEach((dot,i) => {
        if (i === next) dot.setAttribute('aria-current','true');
        else dot.removeAttribute('aria-current');
        slides[i].tabIndex = i === next ? 0 : -1;
      });
    }
    function go(next) {
      next = (next + slides.length) % slides.length;
      const onSlide = track.contains(document.activeElement);
      select(next);
      track.scrollTo({left:next*track.clientWidth,behavior:reduced.matches?'instant':'smooth'});
      if (onSlide) slides[next].focus({preventScroll:true});
    }
    controls.addEventListener('click', event => {
      const button = event.target.closest('button');
      if (button) go(button.dataset.step ? index + Number(button.dataset.step) : Number(button.dataset.photo)-1);
    });
    gallery.addEventListener('keydown', event => {
      if (!['ArrowLeft','ArrowRight'].includes(event.key) || event.target.closest('.song-actions,.catalog-player')) return;
      event.preventDefault();
      go(index + (event.key === 'ArrowRight' ? 1 : -1));
    });
    track.addEventListener('scroll', () => {
      if (drag || !track.clientWidth) return;
      const next = Math.max(0,Math.min(slides.length - 1,Math.round(track.scrollLeft / track.clientWidth)));
      if (index !== next) select(next);
    }, {passive:true});
    // Let touch, pinch and trackpad gestures use native scroll snapping.
    track.addEventListener('pointerdown', event => {
      dragged = false;
      if (event.pointerType !== 'mouse' || event.button !== 0) return;
      drag = {x:event.clientX,left:track.scrollLeft,index};
    });
    track.addEventListener('pointermove', event => {
      if (!drag) return;
      const dx = drag.x - event.clientX;
      if (!dragged && Math.abs(dx) < 8) return;
      dragged = true;
      if (!track.hasPointerCapture(event.pointerId)) track.setPointerCapture(event.pointerId);
      track.dataset.dragging = '';
      track.scrollLeft = drag.left + dx;
    });
    function finish() {
      if (!drag) return;
      const start = drag;
      drag = null;
      if (!dragged) return;
      const dx = track.scrollLeft - start.left;
      delete track.dataset.dragging;
      go(start.index + (Math.abs(dx) > 36 ? Math.sign(dx) : 0));
    }
    for (const type of ['pointerup','pointercancel','lostpointercapture']) track.addEventListener(type,finish);
    track.addEventListener('pointerleave',() => { if (!dragged) drag = null; });
    select(0);
    controls.hidden = false;
  }

  for (const actions of guide.querySelectorAll('.song-actions')) {
    actions.querySelector('a')?.addEventListener('click', () => { playing?.pause(); stopVideo(); });
    const audio = actions.querySelector('audio');
    if (!audio) continue;
    const button = actions.querySelector('[data-preview]');
    const play = button.getAttribute('aria-label');
    function state(active) {
      button.textContent = active ? 'Ⅱ Pause' : '▶ Preview';
      button.setAttribute('aria-label', active ? play.replace(/^Play /,'Pause ') : play);
    }
    audio.addEventListener('play', () => {
      stopVideo();
      if (playing !== audio) playing?.pause();
      playing = audio;
      state(true);
    });
    for (const event of ['pause','ended']) audio.addEventListener(event, () => state(false));
    button.addEventListener('click', async () => {
      if (!audio.paused) return audio.pause();
      try { await audio.play(); }
      catch { button.hidden = true; audio.hidden = false; }
    });
    audio.hidden = true;
    button.hidden = false;
  }
  window.addEventListener('pagehide', () => { playing?.pause(); stopVideo(); });
})();

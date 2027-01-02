// Landing guides work as scrollable links and standard audio controls
// before enhancements. Start a provider player only on an explicit click.
;(() => {
  const guide = document.querySelector('.catalog, .product-topic');
  if (!guide) return;
  let video, dismissAudio = () => {};
  function stopVideo(restore = false) {
    if (!video) return;
    const {player, poster} = video;
    for (const child of player.parentElement.children) child.inert = false;
    player.remove();
    video = null;
    if (restore) poster.focus({preventScroll:true});
  }
  function watch(gallery, poster) {
    const id = poster.dataset.clip;
    if (!/^[a-zA-Z0-9_-]{11}$/.test(id)) return;
    dismissAudio();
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
    for (const child of gallery.children) child.inert = true;
    gallery.append(player);
    const failed = () => {
      const retry = document.createElement('button');
      retry.className = 'catalog-retry';
      retry.type = 'button';
      retry.textContent = 'Try again';
      retry.onclick = () => watch(gallery,poster);
      frame.replaceWith(retry);
    };
    frame.addEventListener('error',failed,{once:true});
    if (navigator.onLine === false) failed();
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
  // Recheck after fonts settle and on orientation changes. Only scroll the
  // horizontal strip, so a bookmarked section keeps its vertical position.
  function revealSelection(strip, smooth = false) {
    const active = strip.querySelector('a[aria-current]');
    if (!active || strip.scrollWidth <= strip.clientWidth) return;
    const tab = active.getBoundingClientRect(), nav = strip.getBoundingClientRect();
    const label = strip.querySelector(':scope > strong');
    const inset = label && getComputedStyle(label).position === 'sticky' ? label.offsetWidth : 0;
    const rtl = getComputedStyle(strip).direction === 'rtl';
    const left = nav.left + (rtl ? 0 : inset), right = nav.right - (rtl ? inset : 0);
    if (tab.left < left || tab.right > right) {
      strip.scrollBy({left:(tab.left + tab.right - left - right) / 2,
        behavior:smooth && !reduced.matches ? 'smooth' : 'instant'});
    }
  }
  const strips = guide.querySelectorAll('.dining-countries,.dining-states,.dining-cities,.dining-tabs,.activity-cities,.activity-tabs,.activity-types,.catalog-years,.catalog-shelves,.catalog-music-filters nav');
  const observer = new ResizeObserver(entries => {
    for (const {target} of entries) revealSelection(target);
  });
  for (const strip of strips) observer.observe(strip);
  document.fonts.ready.then(() => strips.forEach(strip => revealSelection(strip)));
  const shelves = guide.querySelector('.product-browser .catalog-shelves');
  if (shelves) {
    const tabs = [...shelves.querySelectorAll('[data-shelf-link]')];
    const panels = guide.querySelectorAll('.product-browser > [data-shelf]');
    const reveal = () => revealSelection(shelves, true);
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

  // Prefer the visible rankings over a second global playlist request. This
  // keeps the queue in filter order and respects the viewer's hidden pins.
  for (const link of guide.querySelectorAll('.song-full')) {
    link.addEventListener('click', event => {
      const gallery = link.closest('.catalog-gallery') || link.closest('article')?.querySelector('.catalog-gallery');
      if (!gallery || !link.dataset.clip || event.button || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
      event.preventDefault();
      watch(gallery,link);
      gallery.scrollIntoView({block:'nearest'});
    });
  }
  window.addEventListener('pagehide', () => { dismissAudio(); stopVideo(); });
  const songs = Array.from(guide.querySelectorAll('.song-actions:has(audio)'));
  if (!songs.length) return;
  const queue = new Map();
  const dock = document.createElement('section');
  dock.className = 'music-dock';
  dock.hidden = true;
  dock.setAttribute('aria-label','Music player');
  dock.innerHTML = `
    <div class="music-title"><button type="button" data-locate></button><span role="status"></span></div>
    <div class="music-playback" dir="ltr">
      <button type="button" data-prev aria-label="Previous track">|◀</button>
      <button type="button" data-play></button>
      <button type="button" data-next aria-label="Next track">▶|</button>
    </div>
    <div class="music-actions">
      <button type="button" data-continue aria-label="Continue playing when a track ends" title="Continue playing when a track ends">⇥</button>
      <button type="button" data-mute></button>
      <input type="range" dir="ltr" min="0" max="100" value="85" aria-label="Volume" data-volume>
      <button type="button" data-dismiss aria-label="Close player">×</button>
    </div>
    <div class="music-position" dir="ltr"><span>0:00</span>
      <input type="range" min="0" step="0.1" max="0" value="0" aria-label="Seek" data-seek>
      <span>0:00</span>
    </div>`;
  document.body.append(dock);
  const find = selector => dock.querySelector(selector);
  const play = find('[data-play]'), volume = find('[data-volume]'), seek = find('[data-seek]');
  const mute = find('[data-mute]'), next = find('[data-next]'), prev = find('[data-prev]');
  const locate = find('[data-locate]'), status = find('[role=status]'), continuous = find('[data-continue]');
  const setting = 'chronopin_continue_playing';
  let current, source, muted = false, level = .85, auto = true, request = 0;
  try { auto = localStorage.getItem(setting) !== 'false'; } catch {}
  continuous.setAttribute('aria-pressed',auto);
  continuous.onclick = () => {
    auto = !auto;
    continuous.setAttribute('aria-pressed',auto);
    try { localStorage.setItem(setting,String(auto)); } catch {}
  };
  function updateVolume() {
    current.audio.muted = muted;
    current.audio.volume = level;
    volume.value = muted ? 0 : Math.round(level * 100);
    volume.setAttribute('aria-valuetext',volume.value+'%');
    mute.setAttribute('aria-label',muted ? 'Unmute' : 'Mute');
    mute.textContent = muted ? '🔇' : '🔊';
    // Some mobile platforms allow muting, but reserve gain for device buttons.
    volume.disabled = Math.abs(current.audio.volume-level) > .001;
    volume.title = volume.disabled ? 'Use device volume controls' : 'Volume';
  }
  volume.oninput = () => {
    muted = !volume.valueAsNumber;
    if (!muted) level = volume.valueAsNumber / 100;
    updateVolume();
  };
  mute.onclick = () => { muted = !muted; updateVolume(); };
  const clock = seconds => Math.floor(seconds/60)+':'+String(Math.floor(seconds%60)).padStart(2,'0');
  function position() {
    const {currentTime, duration} = current.audio;
    const total = Number.isFinite(duration) && duration > 0 ? duration : 0;
    seek.disabled = !total;
    seek.max = total;
    seek.value = currentTime;
    seek.previousElementSibling.textContent = clock(currentTime);
    seek.nextElementSibling.textContent = clock(total);
    seek.setAttribute('aria-valuetext',clock(currentTime)+' / '+clock(total));
  }
  seek.oninput = () => {
    if (seek.disabled) return;
    current.audio.currentTime = seek.valueAsNumber;
    position();
  };
  function state(track) {
    const active = current === track && !track.audio.paused && !track.audio.ended;
    track.buttons.forEach(button => {
      button.textContent = active ? 'Ⅱ Pause' : '▶ Preview';
      button.setAttribute('aria-label',(active ? 'Pause ' : 'Play ')+track.title+' preview');
    });
    if (track !== current) return;
    play.setAttribute('aria-label',active ? 'Pause' : 'Play');
    play.textContent = active ? 'Ⅱ' : '▶';
    position();
  }
  dismissAudio = (restore = false) => {
    if (!current) return;
    request++;
    const last = current;
    current = null;
    last.audio.pause();
    state(last);
    dock.hidden = true;
    if (restore) source.focus({preventScroll:true});
  };
  async function start(track, button = track.buttons[0]) {
    stopVideo();
    if (current && current !== track) dismissAudio();
    const token = ++request;
    current = track;
    source = button;
    locate.textContent = track.title;
    locate.title = 'Show in rankings';
    status.textContent = track.artist;
    dock.hidden = false;
    updateVolume();
    state(track);
    try {
      if (track.audio.error) track.audio.load();
      if (track.audio.ended) track.audio.currentTime = 0;
      await track.audio.play();
    } catch {
      if (request !== token) return;
      state(track);
      status.textContent = 'Preview unavailable. Press play to retry.';
    }
  }
  function toggle(track,button) {
    if (current !== track || track.audio.paused || track.audio.ended) return start(track,button);
    request++;
    track.audio.pause();
    state(track);
  }
  function step(delta) {
    const list = [...queue.values()];
    start(list[(list.indexOf(current)+delta+list.length)%list.length]);
  }
  prev.onclick = () => step(-1);
  next.onclick = () => step(1);
  play.onclick = () => toggle(current,source);
  locate.onclick = () => { source.scrollIntoView({block:'center'}); source.focus({preventScroll:true}); };
  find('[data-dismiss]').onclick = () => dismissAudio(true);
  dock.onkeydown = e => { if (e.key === 'Escape') dismissAudio(true); };
  for (const song of songs) {
    const audio = song.querySelector('audio');
    const button = song.querySelector('[data-preview]');
    if (!button) continue;
    const {song:title,artist} = song.dataset;
    if (!queue.has(audio.src)) {
      const track = {title,artist,audio,buttons:[]};
      queue.set(audio.src,track);
      for (const event of ['durationchange','loadedmetadata','timeupdate','seeked']) {
        audio.addEventListener(event, () => { if (current === track) position(); });
      }
      for (const event of ['play','pause']) audio.addEventListener(event,() => state(track));
      audio.addEventListener('ended', () => {
        if (current !== track || !audio.ended) return;
        state(track);
        if (auto && queue.size > 1) step(1);
      });
      audio.addEventListener('error', () => {
        if (current !== track) return;
        state(track);
        status.textContent = 'Preview unavailable. Press play to retry.';
      });
    }
    const track = queue.get(audio.src);
    track.buttons.push(button);
    button.onclick = () => toggle(track,button);
    audio.hidden = true;
    button.hidden = false;
  }
  prev.disabled = next.disabled = continuous.disabled = queue.size < 2;
})();

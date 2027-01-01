// Run before stylesheets so first paint uses the visitor's chosen palette.
(() => {
  const system = matchMedia('(prefers-color-scheme: light)');
  let preference;
  try {
    preference = localStorage.getItem('chronopin-theme') || localStorage.getItem('theme');
  } catch {}
  const apply = () => {
    document.documentElement.dataset.theme = ['dark', 'light', 'cream'].includes(preference)
      ? preference : system.matches ? 'light' : 'dark';
  };
  apply();
  system.addEventListener('change', apply);
  window.cpTheme = value => {
    preference = value || 'system';
    apply();
    try { localStorage.setItem('chronopin-theme', preference); } catch {}
  };
})();

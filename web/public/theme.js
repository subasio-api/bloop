// Apply the saved or system theme before first paint, so there is no flash. Keep in sync with src/lib/theme.ts.
// A file of its own because the Content-Security-Policy allows no inline scripts.
(function () {
  var saved = null;
  try {
    saved = localStorage.getItem('bloop-theme');
  } catch {
    // Storage is blocked: follow the system theme.
  }
  var dark = saved ? saved === 'dark' : matchMedia('(prefers-color-scheme: dark)').matches;
  document.documentElement.dataset.theme = dark ? 'dark' : 'light';
  if (saved) {
    document.querySelectorAll('meta[name=theme-color]').forEach(function (m) {
      m.removeAttribute('media');
      m.setAttribute('content', dark ? '#07071a' : '#f5f3ff');
    });
  }
})();

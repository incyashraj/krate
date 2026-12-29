/* Google Analytics, through Google Tag Manager, and only after a yes.

   Until the reader presses Accept on the cookie bar nothing here contacts
   Google and no cookie is set. Decline is kept too, so nobody is asked twice, and the
   answer can be changed on /privacy/ (any element with data-measure-choice
   becomes that control). A browser that sends Global Privacy Control has
   already answered no and is not asked.

   Loaded by /kit/site.js and the docs. The pages it may run on are listed
   below and no others: never sign-in, the account, an organisation, Studio,
   an invite, the investor deck or a page that opens someone's app. A page is
   also skipped when its address carries anything but campaign tags, because
   Google Analytics records the whole address. */
(() => {
  const ID = 'GTM-PG9Q3H8C', KEY = 'krate-measure';
  const PAGES = ['/', '/about/', '/answers/', '/claude/', '/cloud/', '/download/', '/facts/', '/faq/', '/publish/', '/progress/', '/reports/', '/security/', '/studio/'];
  const CAMPAIGN = /^(utm_[a-z_]+|gclid|gbraid|wbraid|via|ref)$/;

  const path = location.pathname.replace(/index\.html$/, '');
  const listed = PAGES.includes(path) || /^\/docs\//.test(path) || /^\/[a-z0-9-]+\.html$/.test(path);
  const plain = [...new URLSearchParams(location.search).keys()].every(k => CAMPAIGN.test(k)) && !/[=&]/.test(location.hash);
  const allowed = listed && plain;
  const refused = navigator.globalPrivacyControl === true;

  const read = () => { try { return localStorage.getItem(KEY); } catch (e) { return 'no'; } };
  const keep = v => { try { localStorage.setItem(KEY, v); return true; } catch (e) { return false; } };

  let started = false;
  const start = () => {
    if (started || !allowed) return;
    started = true;
    window.dataLayer = window.dataLayer || [];
    // Google reads the arguments object itself, so this cannot be an arrow.
    function gtag() { window.dataLayer.push(arguments); }
    // Visits only. Whatever is added in Tag Manager later, ads stay denied.
    gtag('consent', 'default', { analytics_storage: 'granted', ad_storage: 'denied', ad_user_data: 'denied', ad_personalization: 'denied' });
    gtag('set', 'allow_google_signals', false);
    gtag('js', new Date());
    window.dataLayer.push({ 'gtm.start': Date.now(), event: 'gtm.js' });
    const s = document.createElement('script');
    s.async = true;
    s.src = 'https://www.googletagmanager.com/gtm.js?id=' + ID;
    document.head.appendChild(s);
  };

  // A no after a yes also removes what Google Analytics had set.
  const forget = () => {
    const hosts = ['', location.hostname, '.' + location.hostname];
    document.cookie.split(';').map(c => c.split('=')[0].trim()).filter(n => /^_ga/.test(n)).forEach(n =>
      hosts.forEach(h => { document.cookie = n + '=; expires=Thu, 01 Jan 1970 00:00:00 GMT; path=/' + (h ? '; domain=' + h : ''); }));
  };

  let box = null;
  const answer = v => {
    const was = read();
    keep(v);
    if (box) { box.remove(); box = null; }
    if (v === 'yes') start(); else { forget(); if (was === 'yes') { location.reload(); return; } }
    controls();
  };

  const style = () => {
    if (document.getElementById('msr-css')) return;
    const s = document.createElement('style');
    s.id = 'msr-css';
    s.textContent = `
.msr { --mb: #fff; --mi: #1c1c1e; --m2: #52525b; --ml: #e2e2e6; --mk: #0d0d0d; --mki: #fff;
  position: fixed; left: 0; right: 0; bottom: 0; z-index: 40; box-sizing: border-box; padding: 14px 32px;
  display: flex; align-items: center; justify-content: center; gap: 14px 28px; background: var(--mb); border-top: 1px solid var(--ml);
  font: 400 14.5px/1.5 Geist, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; letter-spacing: 0; }
html[data-theme="dark"] .msr, html.navy .msr, html.coal .msr, html.ayu .msr { --mb: #111113; --mi: #f4f4f5; --m2: #a1a1aa; --ml: #2c2c31; --mk: #f4f4f5; --mki: #08080a; }
.msr p { margin: 0; font-size: 14.5px; line-height: 1.5; color: var(--m2); }
.msr p a { color: var(--mi); text-decoration: underline; text-underline-offset: 2px; }
.msr div { display: flex; gap: 8px; flex: none; }
.msr button { min-height: 40px; padding: 0 20px; border-radius: 999px; border: 1px solid var(--ml); background: transparent; color: var(--mi); font: inherit; font-weight: 500; cursor: pointer; }
.msr button[data-a="yes"] { background: var(--mk); border-color: var(--mk); color: var(--mki); }
.msr button:focus-visible { outline: 2px solid #3d6df0; outline-offset: 2px; }
@media (max-width: 640px) { .msr { flex-direction: column; align-items: stretch; padding: 14px 16px calc(14px + env(safe-area-inset-bottom)); } .msr button { flex: 1; min-height: 44px; } }
@media print { .msr { display: none; } }`;
    document.head.appendChild(s);
  };

  const ask = () => {
    style();
    box = document.createElement('section');
    box.className = 'msr';
    box.setAttribute('aria-label', 'Cookies');
    box.innerHTML = '<p>We use cookies to understand how people use Krate and make it better. <a href="/privacy/#website">Privacy policy</a></p>' +
      '<div><button type="button" data-a="no">Decline</button><button type="button" data-a="yes">Accept</button></div>';
    box.addEventListener('click', e => { const b = e.target.closest('button[data-a]'); if (b) answer(b.dataset.a); });
    document.body.appendChild(box);
  };

  // The control on /privacy/: says what the answer is, and changes it.
  const controls = () => document.querySelectorAll('[data-measure-choice]').forEach(el => {
    const yes = read() === 'yes' && !refused;
    el.textContent = '';
    const say = document.createElement('span');
    say.textContent = refused ? 'Analytics cookies are off: your browser asks sites not to track you.' : yes ? 'Analytics cookies are on. ' : 'Analytics cookies are off. ';
    el.appendChild(say);
    if (refused) return;
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'btn ghost sm';
    b.textContent = yes ? 'Turn off' : 'Turn on';
    b.addEventListener('click', () => answer(yes ? 'no' : 'yes'));
    el.appendChild(b);
  });

  controls();
  if (refused || !allowed) return;
  const said = read();
  if (said === 'yes') { start(); return; }
  if (said === 'no') return;
  // On the shortest phones the bar would sit on the page's first button, so
  // there it waits until the reader moves down.
  if (innerHeight < 620) addEventListener('scroll', ask, { once: true, passive: true }); else ask();
})();

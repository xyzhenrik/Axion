/**
 * The site's only script (progressive enhancement; every page is complete without it):
 *  1. reveal       adds .is-in to [data-reveal] blocks at 85% of the viewport height (once)
 *  2. scrub        writes spring-smoothed scroll progress to --p on [data-scrub]
 *  3. nav context  flips the sticky navs light/dark with the section beneath them
 *  4. local nav    marks the chapter in view with aria-current
 *  5. menu         closes the mobile menu on link click / Escape
 */

const root = document.documentElement;
const reduceQuery = matchMedia('(prefers-reduced-motion: reduce)');
const reduced = () => reduceQuery.matches;

/* ---- 1. reveal ---- */
function initReveal(): void {
  document.querySelectorAll<HTMLElement>('[data-reveal-group]').forEach((g) => {
    Array.from(g.children).forEach((child, i) => {
      if (child instanceof HTMLElement) child.style.setProperty('--i', String(i % 4));
    });
  });
  const items = Array.from(document.querySelectorAll<HTMLElement>('[data-reveal], [data-reveal-group] > *'));
  if (reduced() || !('IntersectionObserver' in window)) {
    items.forEach((el) => el.classList.add('is-in'));
    return;
  }
  const io = new IntersectionObserver(
    (entries) => {
      for (const e of entries) {
        if (!e.isIntersecting && e.boundingClientRect.top > 0) continue;
        e.target.classList.add('is-in');
        io.unobserve(e.target);
      }
    },
    { rootMargin: '0px 0px -15% 0px' },
  );
  items.forEach((el) => io.observe(el));
}

/* ---- 2. scroll scrub with a damped spring ---- */
interface Scrub { el: HTMLElement; target: number; value: number; velocity: number; }
const STIFFNESS = 170;
const DAMPING = 26;

function initScrub(): void {
  const scrubs: Scrub[] = Array.from(document.querySelectorAll<HTMLElement>('[data-scrub]')).map((el) => ({
    el, target: 0, value: 0, velocity: 0,
  }));
  if (!scrubs.length || reduced()) return;
  let raf = 0;
  let last = 0;

  const measure = () => {
    for (const s of scrubs) {
      const r = s.el.getBoundingClientRect();
      const span = r.height - innerHeight;
      s.target = span > 0 ? Math.min(1, Math.max(0, -r.top / span)) : 0;
    }
  };
  const tick = (now: number) => {
    const dt = Math.min(0.032, (now - last) / 1000 || 0.016);
    last = now;
    let moving = false;
    for (const s of scrubs) {
      const force = -STIFFNESS * (s.value - s.target) - DAMPING * s.velocity;
      s.velocity += force * dt;
      s.value += s.velocity * dt;
      if (Math.abs(s.velocity) > 0.0005 || Math.abs(s.value - s.target) > 0.0005) moving = true;
      else { s.value = s.target; s.velocity = 0; }
      s.el.style.setProperty('--p', s.value.toFixed(4));
    }
    raf = moving ? requestAnimationFrame(tick) : 0;
  };
  const kick = () => {
    measure();
    if (!raf) { last = performance.now(); raf = requestAnimationFrame(tick); }
  };
  addEventListener('scroll', kick, { passive: true });
  addEventListener('resize', kick);
  // start from the current position without animating in
  measure();
  scrubs.forEach((s) => { s.value = s.target; s.el.style.setProperty('--p', s.value.toFixed(4)); });
}

/* ---- 3 + 4. nav context and chapter highlight ---- */
function initNavs(): void {
  const gnav = document.querySelector<HTMLElement>('[data-nav]');
  const lnav = document.querySelector<HTMLElement>('[data-localnav]');
  const sections = Array.from(document.querySelectorAll<HTMLElement>('[data-theme-section]'));
  const links = lnav ? Array.from(lnav.querySelectorAll<HTMLAnchorElement>('a[data-target]')) : [];
  const targets = links
    .map((a) => ({ a, el: document.getElementById(a.dataset.target ?? '') }))
    .filter((t): t is { a: HTMLAnchorElement; el: HTMLElement } => t.el !== null);
  if (!gnav && !lnav) return;

  let ticking = false;
  const themeAt = (y: number): 'light' | 'dark' => {
    for (const s of sections) {
      const r = s.getBoundingClientRect();
      if (r.top <= y && r.bottom > y) {
        const t = s.dataset.themeSection;
        return t === 'dark' || t === 'accent' ? 'dark' : 'light';
      }
    }
    return 'light';
  };
  const update = () => {
    ticking = false;
    const lh = lnav ? lnav.getBoundingClientRect() : null;
    if (gnav) {
      const ctx = themeAt(gnav.getBoundingClientRect().bottom - 1);
      if (gnav.dataset.ctx !== ctx) gnav.dataset.ctx = ctx;
    }
    if (lnav && lh) {
      const ctx = themeAt(lh.bottom - 1);
      if (lnav.dataset.ctx !== ctx) lnav.dataset.ctx = ctx;
      // current chapter: last target whose top is above the middle of the area below the navs
      const line = lh.bottom + innerHeight * 0.3;
      let current: HTMLAnchorElement | null = null;
      for (const t of targets) if (t.el.getBoundingClientRect().top <= line) current = t.a;
      for (const t of targets) {
        if (t.a === current) t.a.setAttribute('aria-current', 'true');
        else t.a.removeAttribute('aria-current');
      }
    }
  };
  const onScroll = () => { if (!ticking) { ticking = true; requestAnimationFrame(update); } };
  addEventListener('scroll', onScroll, { passive: true });
  addEventListener('resize', onScroll);
  update();
}

/* ---- 5. mobile menu ---- */
function initMenu(): void {
  const menu = document.querySelector<HTMLDetailsElement>('[data-menu]');
  if (!menu) return;
  menu.querySelectorAll('a').forEach((a) => a.addEventListener('click', () => { menu.open = false; }));
  addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && menu.open) { menu.open = false; menu.querySelector('summary')?.focus(); }
  });
  // leaving the phone layout while it is open must not leave the page scroll-locked
  matchMedia('(min-width: 761px)').addEventListener('change', (e) => { if (e.matches) menu.open = false; });
}

root.classList.add('enhanced');
initReveal();
initScrub();
initNavs();
initMenu();

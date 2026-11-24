/**
 * The site's only script (progressive enhancement; every page is complete without it):
 *  1. carnival  the coloured greeting words pop in one after another when their tile scrolls into view
 *  2. menu      closes the mobile menu on link click / Escape
 * No scroll-driven layout, no reveal-on-scroll: the page is static content.
 */

const root = document.documentElement;
const reduced = matchMedia('(prefers-reduced-motion: reduce)');

/* ---- 1. carnival: 8 words, 550 ms each, 350 ms apart, played once ---- */
function initCarnival(): void {
  const el = document.querySelector<HTMLElement>('[data-carnival]');
  if (!el || reduced.matches || !('IntersectionObserver' in window) || !('animate' in el)) return;
  const words = Array.from(el.querySelectorAll<HTMLElement>('span')).sort(
    (a, b) => Number(a.dataset.order) - Number(b.dataset.order),
  );
  const tile = el.closest('.tile') ?? el;
  el.classList.add('is-armed');
  const play = () => {
    words.forEach((w, i) => {
      w.animate(
        [
          { opacity: 0, transform: 'scale(.95)', offset: 0 },
          { opacity: 1, transform: 'scale(.95)', offset: 0.0727 },
          { transform: 'scale(1.15)', offset: 0.7091 },
          { transform: 'scale(1)', offset: 0.8545 },
          { transform: 'scale(1.05)', offset: 0.9273 },
          { opacity: 1, transform: 'scale(1)', offset: 1 },
        ],
        { duration: 550, delay: i * 350, easing: 'cubic-bezier(.65,.05,.36,1)', fill: 'both' },
      );
    });
  };
  const io = new IntersectionObserver(
    (entries) => {
      for (const e of entries) {
        if (!e.isIntersecting) continue;
        play();
        io.disconnect();
      }
    },
    { rootMargin: '0px 0px -40% 0px' },
  );
  io.observe(tile);
}

/* ---- 2. mobile menu ---- */
function initMenu(): void {
  const menu = document.querySelector<HTMLDetailsElement>('[data-menu]');
  if (!menu) return;
  menu.querySelectorAll('a').forEach((a) => a.addEventListener('click', () => { menu.open = false; }));
  addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && menu.open) { menu.open = false; menu.querySelector('summary')?.focus(); }
  });
  matchMedia('(min-width: 761px)').addEventListener('change', (e) => { if (e.matches) menu.open = false; });
}

root.classList.add('enhanced');
initCarnival();
initMenu();

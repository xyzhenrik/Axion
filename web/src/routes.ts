/**
 * Route registry: every page that exists, with its English and German path.
 * Paths are site-relative, lowercase, trailing slash; `withBase()` adds the base path.
 * hreflang, the language switch, breadcrumbs, the sitemap and llms.txt are all generated from here.
 */
import type { Lang } from './i18n';

export type RouteKey =
  | 'home'
  | 'features'
  | 'download'
  | 'downloadLinux'
  | 'downloadMacos'
  | 'downloadWindows'
  | 'privacyPolicy'
  | 'licenses'
  | 'security'
  | 'imprint';

export interface RouteDef {
  en: string;
  de: string;
  /** Parent route for breadcrumbs. */
  parent?: RouteKey;
  /** Short label (English source; translated with tr()). */
  label: string;
  /** Goes into sitemap.xml. */
  indexable: boolean;
}

export const routes: Record<RouteKey, RouteDef> = {
  home: { en: '/', de: '/de/', label: 'Home', indexable: true },
  features: { en: '/features/', de: '/de/funktionen/', parent: 'home', label: 'Features', indexable: true },
  download: { en: '/download/', de: '/de/download/', parent: 'home', label: 'Download', indexable: true },
  downloadLinux: { en: '/download/linux/', de: '/de/download/linux/', parent: 'download', label: 'Linux', indexable: true },
  downloadMacos: { en: '/download/macos/', de: '/de/download/macos/', parent: 'download', label: 'macOS', indexable: true },
  downloadWindows: { en: '/download/windows/', de: '/de/download/windows/', parent: 'download', label: 'Windows', indexable: true },
  privacyPolicy: { en: '/privacy-policy/', de: '/de/datenschutzerklaerung/', parent: 'home', label: 'Privacy policy', indexable: true },
  licenses: { en: '/licenses/', de: '/de/lizenzen/', parent: 'home', label: 'Licenses', indexable: true },
  security: { en: '/security/', de: '/de/sicherheit/', parent: 'home', label: 'Security', indexable: true },
  imprint: { en: '/imprint/', de: '/de/impressum/', parent: 'home', label: 'Imprint', indexable: true },
};

export const routeKeys = Object.keys(routes) as RouteKey[];

export function routePath(key: RouteKey, lang: Lang): string {
  return routes[key][lang];
}

/** Chain of routes from the root to `key`, inclusive. */
export function trail(key: RouteKey): RouteKey[] {
  const out: RouteKey[] = [];
  let cur: RouteKey | undefined = key;
  while (cur) {
    out.unshift(cur);
    cur = routes[cur].parent;
  }
  return out;
}

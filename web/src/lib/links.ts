import { withBase, absoluteUrl } from '../config';
import { routes, type RouteKey } from '../routes';
import type { Lang } from '../i18n';

/** Base-aware href of a route in a language. */
export function href(key: RouteKey, lang: Lang): string {
  return withBase(routes[key][lang]);
}

/** Absolute canonical URL of a route in a language. */
export function abs(key: RouteKey, lang: Lang): string {
  return absoluteUrl(routes[key][lang]);
}

/** Base-aware URL of a file in `public/` ("/favicon.svg"). */
export function asset(path: string): string {
  return withBase(path);
}

/** Absolute URL of a file in `public/`. */
export function absAsset(path: string): string {
  return absoluteUrl(path);
}

/** Base-aware "#fragment" link on a route. */
export function hrefHash(key: RouteKey, lang: Lang, hash: string): string {
  return `${href(key, lang)}#${hash}`;
}

/**
 * One place for everything deployment- or owner-specific.
 *
 * SITE_URL and BASE_PATH come from the environment so the same build works on
 * GitHub Pages (https://<user>.github.io + /<repo>) and later on a custom domain
 * (https://example.org + /). Nothing else in the code base hard-codes either.
 */

const env = (typeof process !== 'undefined' ? process.env : {}) as Record<string, string | undefined>;

/** Canonical origin, no trailing slash. PLACEHOLDER until the domain is decided. */
export const SITE_URL = (env.SITE_URL?.trim() || 'https://axion.example').replace(/\/+$/, '');

/** Sub-path the site is served under: "/" or "/repo" (leading slash, no trailing slash except root). */
function normaliseBase(value: string | undefined): string {
  const v = (value ?? '/').trim();
  if (v === '' || v === '/') return '/';
  return '/' + v.replace(/^\/+|\/+$/g, '');
}
export const BASE_PATH = normaliseBase(env.BASE_PATH);

export const REPO_URL = 'https://github.com/xyzhenrik/Axion';
export const RELEASES_URL = `${REPO_URL}/releases`;
export const RELEASES_LATEST_URL = `${REPO_URL}/releases/latest`;
export const RELEASES_FEED_URL = `${REPO_URL}/releases.atom`;
export const ISSUES_URL = `${REPO_URL}/issues`;
export const DOCS_URL = `${REPO_URL}/tree/main/docs`;
export const LICENSE_NAME = 'MIT';

/** Latest release shown on the site. Update when a release is cut (Phase 2: generate from CI). */
export const LATEST_VERSION = '0.4.1';

/**
 * Operator of the website, for the imprint (Impressum). The owner fills these in.
 * They are deliberately empty: they must never be invented. The imprint page shows
 * a visible notice for every empty field.
 */
export const OPERATOR = {
  name: '',
  street: '',
  postalCodeAndCity: '',
  country: '',
  email: '',
  phone: '',
};

/** Prefix an internal path ("/download/") with the base path. Trailing slash is kept. */
export function withBase(path: string): string {
  const p = path.startsWith('/') ? path : '/' + path;
  return BASE_PATH === '/' ? p : BASE_PATH + p;
}

/** Absolute URL for a site path ("/download/" -> SITE_URL + base + "/download/"). */
export function absoluteUrl(path: string): string {
  return SITE_URL + withBase(path);
}

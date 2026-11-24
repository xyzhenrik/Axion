/**
 * JSON-LD builders. Every node has a stable @id; a page ships one @graph.
 * Only visible, true facts go in: no ratings, no reviews, no unreleased operating systems.
 */
import { SITE_URL, REPO_URL, LICENSE_NAME, LATEST_VERSION, absoluteUrl } from '../config';

export type JsonLd = Record<string, unknown>;

const ID = {
  org: () => `${absoluteUrl('/')}#org`,
  site: () => `${absoluteUrl('/')}#website`,
  app: () => `${absoluteUrl('/')}#app`,
};
export const ids = ID;

export function organization(): JsonLd {
  return {
    '@type': 'Organization',
    '@id': ID.org(),
    name: 'Axion',
    url: absoluteUrl('/'),
    logo: absoluteUrl('/axion-tile-dark.svg'),
    sameAs: [REPO_URL],
  };
}

export function website(): JsonLd {
  return {
    '@type': 'WebSite',
    '@id': ID.site(),
    url: absoluteUrl('/'),
    name: 'Axion',
    publisher: { '@id': ID.org() },
    inLanguage: ['en', 'de'],
  };
}

/** Linux only until other platforms are actually released. */
export function softwareApplication(opts: { downloadUrl: string; description: string; screenshot?: string }): JsonLd {
  return {
    '@type': 'SoftwareApplication',
    '@id': ID.app(),
    name: 'Axion',
    description: opts.description,
    applicationCategory: 'BrowserApplication',
    operatingSystem: ['Linux'],
    softwareVersion: LATEST_VERSION,
    downloadUrl: opts.downloadUrl,
    installUrl: opts.downloadUrl,
    license: 'https://opensource.org/licenses/MIT',
    isAccessibleForFree: true,
    offers: { '@type': 'Offer', price: '0', priceCurrency: 'EUR' },
    softwareRequirements: 'x86_64 Linux, glibc 2.39 or newer, Vulkan-capable GPU',
    publisher: { '@id': ID.org() },
    ...(opts.screenshot ? { screenshot: opts.screenshot } : {}),
  };
}

export function breadcrumbList(items: { name: string; url: string }[]): JsonLd {
  return {
    '@type': 'BreadcrumbList',
    itemListElement: items.map((it, i) => ({
      '@type': 'ListItem',
      position: i + 1,
      name: it.name,
      item: it.url,
    })),
  };
}

export function faqPage(qa: { q: string; a: string }[]): JsonLd {
  return {
    '@type': 'FAQPage',
    mainEntity: qa.map(({ q, a }) => ({
      '@type': 'Question',
      name: q,
      acceptedAnswer: { '@type': 'Answer', text: a },
    })),
  };
}

export function webPage(opts: { url: string; name: string; description: string; lang: string }): JsonLd {
  return {
    '@type': 'WebPage',
    '@id': `${opts.url}#webpage`,
    url: opts.url,
    name: opts.name,
    description: opts.description,
    inLanguage: opts.lang,
    isPartOf: { '@id': ID.site() },
  };
}

export function article(opts: {
  url: string;
  headline: string;
  description: string;
  lang: string;
  datePublished: string;
  dateModified?: string;
  image?: string;
}): JsonLd {
  return {
    '@type': 'Article',
    '@id': `${opts.url}#article`,
    mainEntityOfPage: opts.url,
    headline: opts.headline,
    description: opts.description,
    inLanguage: opts.lang,
    datePublished: opts.datePublished,
    dateModified: opts.dateModified ?? opts.datePublished,
    author: { '@id': ID.org() },
    publisher: { '@id': ID.org() },
    ...(opts.image ? { image: opts.image } : {}),
  };
}

export function graph(nodes: JsonLd[]): JsonLd {
  return { '@context': 'https://schema.org', '@graph': nodes };
}

export { SITE_URL, LICENSE_NAME };

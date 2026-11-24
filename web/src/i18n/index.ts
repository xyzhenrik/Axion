/**
 * Translation helper, modelled on the app's tr-with-English-source convention (crates/axion-i18n):
 * the English source text is the key, German lives in `de.json`.
 *
 * Rules:
 *  - Always pass a plain string literal to the tr function: `scripts/check-i18n.mjs` scans the source
 *    for those literals and fails when `de.json` lacks one (or contains a stale one).
 *  - A missing German string throws at build time, so no page can ship half translated.
 */
import de from './de.json';

export type Lang = 'en' | 'de';
export const LANGS: Lang[] = ['en', 'de'];
export const DEFAULT_LANG: Lang = 'en';

export const LOCALE: Record<Lang, { html: string; og: string; name: string }> = {
  en: { html: 'en', og: 'en_US', name: 'English' },
  de: { html: 'de', og: 'de_DE', name: 'Deutsch' },
};

const dict = de as Record<string, string>;

export type Tr = (source: string) => string;

export function useTr(lang: Lang): Tr {
  if (lang === 'en') return (s) => s;
  return (s) => {
    const hit = dict[s];
    if (hit === undefined) throw new Error(`Missing German translation for: ${JSON.stringify(s)}`);
    return hit;
  };
}

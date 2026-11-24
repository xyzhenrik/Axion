import { defineConfig } from 'astro/config';
import { SITE_URL, BASE_PATH } from './src/config';

// https://astro.build/config
export default defineConfig({
  site: SITE_URL,
  base: BASE_PATH,
  output: 'static',
  trailingSlash: 'always',
  build: {
    format: 'directory',
    inlineStylesheets: 'auto',
  },
  compressHTML: true,
  devToolbar: { enabled: false },
  i18n: {
    locales: ['en', 'de'],
    defaultLocale: 'en',
    routing: { prefixDefaultLocale: false },
  },
  image: {
    // Screenshots arrive as PNG captures; <Screenshot> emits AVIF + WebP + fallback.
    layout: 'constrained',
  },
});

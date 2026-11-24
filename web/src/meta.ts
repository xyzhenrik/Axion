/**
 * Title and description of every route, per language (descriptions 120-160 characters).
 * Single source for <title>, meta description, Open Graph, JSON-LD, the OG image and llms.txt.
 * Title = page part only; the brand is appended by <Seo> (except where `full` is set).
 */
import { useTr, type Lang } from './i18n';
import type { RouteKey } from './routes';

export interface Meta {
  title: string;
  description: string;
  /** Title is complete already (no " | Axion" suffix). */
  full?: boolean;
}

export function metaFor(key: RouteKey, lang: Lang): Meta {
  const tr = useTr(lang);
  switch (key) {
    case 'home':
      return {
        full: true,
        title: tr('Axion: Liquid Glass Browser for Linux'),
        description: tr(
          'Axion is a Liquid Glass web browser for Linux with a Safari-style sidebar and tab overview, built-in Shields, tab freezing and its own media player. Free and open source.',
        ),
      };
    case 'features':
      return {
        title: tr('Features: glass, Shields, tabs, media'),
        description: tr(
          'What Axion does: Liquid Glass interface, Safari-style layout, Shields content blocking, tab freezing with a memory budget, a media player and a password vault.',
        ),
      };
    case 'download':
      return {
        full: true,
        title: tr('Download Axion for Linux (AppImage, tar.gz)'),
        description: tr(
          'Download Axion for Linux as an AppImage or tar.gz from GitHub Releases. Free and open source. macOS and Windows builds do not exist yet.',
        ),
      };
    case 'downloadLinux':
      return {
        title: tr('Axion for Linux: install and requirements'),
        description: tr(
          'Install Axion on Linux without root: AppImage or tarball, x86_64, glibc 2.39 or newer, Vulkan GPU, Wayland or X11. Checksums and release notes included.',
        ),
      };
    case 'downloadMacos':
      return {
        title: tr('Axion for macOS: not available yet'),
        description: tr(
          'Axion is Linux-only today. There is no macOS version and no release date. Follow the GitHub releases feed to learn when that changes.',
        ),
      };
    case 'downloadWindows':
      return {
        title: tr('Axion for Windows: not available yet'),
        description: tr(
          'Axion is Linux-only today. There is no Windows version and no release date. Follow the GitHub releases feed to learn when that changes.',
        ),
      };
    case 'privacyPolicy':
      return {
        title: tr('Privacy policy'),
        description: tr(
          'What this website and the Axion browser do with your data: no cookies, no analytics, no telemetry. The only thing Axion sends by itself is a release check.',
        ),
      };
    case 'licenses':
      return {
        title: tr('Open source licenses'),
        description: tr(
          'Axion is released under the MIT license. This page lists the license text and the third-party licenses of components Axion includes.',
        ),
      };
    case 'security':
      return {
        title: tr('Security'),
        description: tr(
          'How to report a vulnerability in Axion, and a short summary of how the password vault protects your data.',
        ),
      };
    case 'imprint':
      return {
        title: tr('Imprint'),
        description: tr('Legal notice and contact details of the operator of this website, and how to reach the project through GitHub.'),
      };
  }
}

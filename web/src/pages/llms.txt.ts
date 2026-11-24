import type { APIRoute } from 'astro';
import { routes, routeKeys } from '../routes';
import { metaFor } from '../meta';
import { abs } from '../lib/links';
import { REPO_URL, RELEASES_URL, DOCS_URL } from '../config';

/** English-only llms.txt: a factual summary (from README.md) plus the key pages, generated from the route registry. */
export const GET: APIRoute = () => {
  const pages = routeKeys
    .filter((k) => routes[k].indexable && k !== 'home')
    .map((k) => `- [${metaFor(k, 'en').title}](${abs(k, 'en')}): ${metaFor(k, 'en').description}`)
    .join('\n');
  const body = `# Axion

> Axion is a free, open source (MIT) web browser for Linux with a Liquid Glass interface modelled on Safari on iPadOS. It is written in Rust, renders Chromium (via CEF) with wgpu, and ships with built-in content blocking (Shields), tab freezing with a memory budget and its own media player. It is in early alpha (0.x). Only Linux x86_64 releases exist; there is no macOS or Windows version.

## Key pages

- [Home](${abs('home', 'en')}): overview of Axion
${pages}

## Source and documentation

- [Source code](${REPO_URL}): GitHub repository
- [Documentation](${DOCS_URL}): user documentation in the repository
- [Releases](${RELEASES_URL}): AppImage and tarball downloads with SHA256SUMS

## Notes

- Axion is independent of Apple, Google and Brave.
- The website has a German translation under ${abs('home', 'de')}.
`;
  return new Response(body, { headers: { 'Content-Type': 'text/plain; charset=utf-8' } });
};

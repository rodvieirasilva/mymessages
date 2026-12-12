import type { ReactNode } from 'react';

const URL_RE = /\b(?:https?:\/\/|www\.)[^\s<>"']+/gi;

/**
 * Split plain text into React nodes, rendering http(s)/www links as anchors.
 * Never injects HTML - the text stays text, so it is XSS-safe.
 */
export function linkify(text: string): ReactNode[] {
  const nodes: ReactNode[] = [];
  let last = 0;
  let key = 0;

  for (const match of text.matchAll(URL_RE)) {
    const raw = match[0];
    const start = match.index ?? 0;
    if (start > last) nodes.push(text.slice(last, start));

    const trailing = raw.match(/[.,;:!?)\]]+$/)?.[0] ?? '';
    const url = trailing ? raw.slice(0, raw.length - trailing.length) : raw;
    const href = /^https?:\/\//i.test(url) ? url : `https://${url}`;
    nodes.push(
      <a
        key={`link-${key++}`}
        href={href}
        target="_blank"
        rel="noopener noreferrer"
        onClick={(e) => e.stopPropagation()}
        className="underline decoration-1 underline-offset-2 text-blue-600 dark:text-blue-400 break-all"
      >
        {url}
      </a>,
    );
    if (trailing) nodes.push(trailing);
    last = start + raw.length;
  }

  if (last < text.length) nodes.push(text.slice(last));
  return nodes;
}

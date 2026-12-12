import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { linkify } from './linkify';

afterEach(cleanup);

describe('linkify', () => {
  it('renders http(s) and www links as safe anchors', () => {
    render(
      <div>
        {linkify(
          'Veja https://example.com/a?b=1 e www.foo.org, depois (http://bar.dev/x). Fim',
        )}
      </div>,
    );
    const links = screen.getAllByRole('link') as HTMLAnchorElement[];
    expect(links.map((a) => a.getAttribute('href'))).toEqual([
      'https://example.com/a?b=1',
      'https://www.foo.org',
      'http://bar.dev/x',
    ]);
    for (const link of links) {
      expect(link.target).toBe('_blank');
      expect(link.rel).toBe('noopener noreferrer');
    }
    // Trailing punctuation stays text, not part of the link.
    expect(screen.getByText(/, depois/)).toBeTruthy();
  });

  it('keeps plain text unchanged', () => {
    render(<div>{linkify('sem links aqui, apenas 123 e texto')}</div>);
    expect(screen.queryByRole('link')).toBeNull();
    expect(screen.getByText('sem links aqui, apenas 123 e texto')).toBeTruthy();
  });
});

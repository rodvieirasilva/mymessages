import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { QUERY_EXAMPLE_GROUPS, SearchExamples } from './SearchExamples';

afterEach(cleanup);

describe('SearchExamples', () => {
  it('opens the dialog, lists grouped examples, and picks one', () => {
    const onPick = vi.fn();
    render(<SearchExamples onPick={onPick} />);

    const trigger = screen.getByRole('button', { name: 'Query examples' });
    expect(trigger.getAttribute('aria-expanded')).toBe('false');
    fireEvent.click(trigger);
    expect(trigger.getAttribute('aria-expanded')).toBe('true');

    expect(screen.getByRole('heading', { name: 'Query examples' })).toBeTruthy();
    for (const group of QUERY_EXAMPLE_GROUPS) {
      expect(screen.getByRole('heading', { name: group.title })).toBeTruthy();
    }

    fireEvent.click(screen.getByText('after:2026-11-01 before:2026-12-01'));
    expect(onPick).toHaveBeenCalledWith('after:2026-11-01 before:2026-12-01');
    expect(trigger.getAttribute('aria-expanded')).toBe('false');
  });

  it('closes with the close button', () => {
    const onPick = vi.fn();
    render(<SearchExamples onPick={onPick} />);
    const trigger = screen.getByRole('button', { name: 'Query examples' });
    fireEvent.click(trigger);
    fireEvent.click(screen.getByLabelText('Close query examples'));
    expect(trigger.getAttribute('aria-expanded')).toBe('false');
    expect(screen.getByTestId('query-examples-dialog').hasAttribute('open')).toBe(false);
    expect(onPick).not.toHaveBeenCalled();
  });
});

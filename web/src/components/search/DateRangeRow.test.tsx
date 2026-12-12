import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DateRangeRow } from './DateRangeRow';

afterEach(cleanup);

describe('DateRangeRow', () => {
  it('renders presets and emits date patches', () => {
    const onChange = vi.fn();
    render(<DateRangeRow onChange={onChange} />);

    expect(screen.getByText('Date:')).toBeTruthy();

    fireEvent.click(screen.getByText('Today'));
    expect(onChange).toHaveBeenCalledWith(
      expect.objectContaining({
        from_date: expect.stringMatching(/^\d{4}-\d{2}-\d{2}$/),
        to_date: expect.stringMatching(/^\d{4}-\d{2}-\d{2}$/),
      }),
    );

    onChange.mockClear();
    fireEvent.click(screen.getByText('7d'));
    const range = onChange.mock.calls[0][0] as { from_date: string; to_date: string };
    expect(range.from_date < range.to_date).toBe(true);

    onChange.mockClear();
    fireEvent.click(screen.getByText('All'));
    expect(onChange).toHaveBeenCalledWith({ from_date: undefined, to_date: undefined });
  });

  it('edits from/to inputs, clears, and blurs on Enter', () => {
    const onChange = vi.fn();
    render(<DateRangeRow from="2026-01-01" to="2026-02-01" onChange={onChange} />);

    const to = screen.getByLabelText('To date') as HTMLInputElement;
    fireEvent.change(to, { target: { value: '2026-03-15' } });
    expect(onChange).toHaveBeenCalledWith({ to_date: '2026-03-15' });

    onChange.mockClear();
    const from = screen.getByLabelText('From date') as HTMLInputElement;
    from.focus();
    fireEvent.keyDown(from, { key: 'Enter' });
    expect(document.activeElement).not.toBe(from);

    fireEvent.change(from, { target: { value: '' } });
    expect(onChange).toHaveBeenCalledWith({ from_date: undefined });

    onChange.mockClear();
    fireEvent.click(screen.getByLabelText('Clear date filter'));
    expect(onChange).toHaveBeenCalledWith({ from_date: undefined, to_date: undefined });
  });
});

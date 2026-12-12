import { X } from 'lucide-react';
import type { SearchFilters } from '../../types';

export interface DateRangeRowProps {
  from?: string;
  to?: string;
  onChange: (patch: Partial<SearchFilters>) => void;
}

function isoDate(d: Date): string {
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

function daysAgo(n: number): string {
  const d = new Date();
  d.setDate(d.getDate() - n);
  return isoDate(d);
}

const PRESETS: Array<{ label: string; range: () => Pick<SearchFilters, 'from_date' | 'to_date'> }> = [
  { label: 'All', range: () => ({ from_date: undefined, to_date: undefined }) },
  {
    label: 'Today',
    range: () => ({ from_date: isoDate(new Date()), to_date: isoDate(new Date()) }),
  },
  { label: '7d', range: () => ({ from_date: daysAgo(6), to_date: isoDate(new Date()) }) },
  { label: '30d', range: () => ({ from_date: daysAgo(29), to_date: isoDate(new Date()) }) },
];

/**
 * Compact date-range filter: quick presets plus native date inputs.
 * Enter in either input applies immediately (blur) and the inputs are
 * inclusive on both ends (`to` covers the whole day server-side).
 */
export function DateRangeRow({ from, to, onChange }: DateRangeRowProps) {
  const active = Boolean(from || to);

  return (
    <div
      className="flex flex-wrap items-center gap-1.5"
      data-testid="facet-group"
      data-facet-group="date"
    >
      <span className="text-[11px] font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
        Date:
      </span>
      <div className="flex flex-wrap items-center gap-1">
        {PRESETS.map((p) => {
          const range = p.range();
          const presetActive =
            p.label === 'All' ? !active : from === range.from_date && to === range.to_date;
          return (
            <button
              key={p.label}
              type="button"
              data-testid={`facet-date-preset-${p.label.toLowerCase()}`}
              data-facet-value={p.label.toLowerCase()}
              aria-pressed={presetActive}
              onClick={() => onChange(range)}
              className={`rounded-full px-2.5 py-0.5 text-xs font-medium transition-colors whitespace-nowrap ${
                presetActive
                  ? 'bg-blue-600 text-white'
                  : 'bg-slate-200/80 dark:bg-slate-800 text-slate-700 dark:text-slate-300 hover:bg-slate-300 dark:hover:bg-slate-700'
              }`}
            >
              {p.label}
            </button>
          );
        })}
        <label className="sr-only" htmlFor="facet-date-from">
          From date
        </label>
        <input
          id="facet-date-from"
          type="date"
          value={from ?? ''}
          max={to}
          data-testid="facet-date-from"
          onChange={(e) => onChange({ from_date: e.target.value || undefined })}
          onKeyDown={(e) => {
            if (e.key === 'Enter') e.currentTarget.blur();
          }}
          className="rounded-md border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-1.5 py-0.5 text-xs text-slate-700 dark:text-slate-300"
        />
        <span aria-hidden="true" className="text-xs text-slate-400">
          –
        </span>
        <label className="sr-only" htmlFor="facet-date-to">
          To date
        </label>
        <input
          id="facet-date-to"
          type="date"
          value={to ?? ''}
          min={from}
          data-testid="facet-date-to"
          onChange={(e) => onChange({ to_date: e.target.value || undefined })}
          onKeyDown={(e) => {
            if (e.key === 'Enter') e.currentTarget.blur();
          }}
          className="rounded-md border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-1.5 py-0.5 text-xs text-slate-700 dark:text-slate-300"
        />
        {active && (
          <button
            type="button"
            data-testid="facet-date-clear"
            aria-label="Clear date filter"
            onClick={() => onChange({ from_date: undefined, to_date: undefined })}
            className="rounded-full p-0.5 text-slate-400 hover:text-slate-600 dark:hover:text-slate-200"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        )}
      </div>
    </div>
  );
}

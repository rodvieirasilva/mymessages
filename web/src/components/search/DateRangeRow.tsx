import { X } from 'lucide-react';
import type { SearchFilters } from '../../types';
import { useI18n } from '../../i18n';
import type { MessageKey } from '../../i18n';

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

const PRESETS: Array<{ labelKey: MessageKey; range: () => Pick<SearchFilters, 'from_date' | 'to_date'> }> = [
  { labelKey: 'facets.all', range: () => ({ from_date: undefined, to_date: undefined }) },
  {
    labelKey: 'date.today',
    range: () => ({ from_date: isoDate(new Date()), to_date: isoDate(new Date()) }),
  },
  { labelKey: 'date.last7', range: () => ({ from_date: daysAgo(6), to_date: isoDate(new Date()) }) },
  { labelKey: 'date.last30', range: () => ({ from_date: daysAgo(29), to_date: isoDate(new Date()) }) },
];

/**
 * Compact date-range filter: quick presets plus native date inputs.
 * Enter in either input applies immediately (blur) and the inputs are
 * inclusive on both ends (`to` covers the whole day server-side).
 */
export function DateRangeRow({ from, to, onChange }: DateRangeRowProps) {  const { t } = useI18n();

  const active = Boolean(from || to);

  return (
    <div
      className="flex flex-wrap items-center gap-1.5"
      data-testid="facet-group"
      data-facet-group="date"
    >
      <span className="text-[11px] font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
        {t('facets.date')}:
      </span>
      <div className="flex flex-wrap items-center gap-1">
        {PRESETS.map((p) => {
          const range = p.range();
          const presetActive =
            p.labelKey === 'facets.all' ? !active : from === range.from_date && to === range.to_date;
          return (
            <button
              key={p.labelKey}
              type="button"
              data-testid={`facet-date-preset-${p.labelKey.split('.').pop()}`}
              data-facet-value={p.labelKey.split('.').pop()}
              aria-pressed={presetActive}
              onClick={() => onChange(range)}
              className={`rounded-full px-2.5 py-0.5 text-xs font-medium transition-colors whitespace-nowrap ${
                presetActive
                  ? 'bg-blue-600 text-white'
                  : 'bg-slate-200/80 dark:bg-slate-800 text-slate-700 dark:text-slate-300 hover:bg-slate-300 dark:hover:bg-slate-700'
              }`}
            >
              {t(p.labelKey)}
            </button>
          );
        })}
        <label className="sr-only" htmlFor="facet-date-from">
          {t('date.from')}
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
          {t('date.to')}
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
            aria-label={t('date.clear')}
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

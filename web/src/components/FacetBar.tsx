import type { AccountSummary, SearchFilters } from '../types';
import { DateRangeRow } from './search/DateRangeRow';
import { useI18n } from '../i18n';

export interface FacetBarProps {
  filters: SearchFilters;
  accounts: AccountSummary[];
  onChange: (updated: Partial<SearchFilters>) => void;
}

interface PillOption {
  label: string;
  value: string | undefined;
}

function FacetRow({
  label,
  options,
  current,
  onSelect,
}: {
  label: string;
  options: PillOption[];
  current: string | undefined;
  onSelect: (val: string | undefined) => void;
}) {
  return (
    <div
      className="flex flex-wrap items-center gap-1.5"
      data-testid="facet-group"
      data-facet-group={label.toLowerCase()}
    >
      <span className="text-[11px] font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
        {label}:
      </span>
      <div className="flex flex-wrap items-center gap-1">
        {options.map((opt) => {
          const active = opt.value === current;
          return (
            <button
              key={opt.label}
              type="button"
              data-testid="facet-pill"
              data-facet-value={opt.value || 'all'}
              onClick={() => onSelect(opt.value)}
              className={`rounded-full px-2.5 py-0.5 text-xs font-medium transition-colors whitespace-nowrap ${
                active
                  ? 'bg-blue-600 text-white'
                  : 'bg-slate-200/80 dark:bg-slate-800 text-slate-700 dark:text-slate-300 hover:bg-slate-300 dark:hover:bg-slate-700'
              }`}
            >
              {opt.label}
            </button>
          );
        })}
      </div>
    </div>
  );
}

export function FacetBar({ filters, accounts, onChange }: FacetBarProps) {  const { t } = useI18n();

  const accountOptions: PillOption[] = [
    { label: t('facets.all'), value: undefined },
    ...accounts.map((a) => ({ label: a.display_name || a.alias || a.name, value: a.id })),
  ];

  const sourceOptions: PillOption[] = [
    { label: t('facets.all'), value: undefined },
    { label: t('facets.source.whatsapp'), value: 'whatsapp' },
    { label: t('facets.source.telegram'), value: 'telegram' },
    { label: t('facets.source.sms'), value: 'sms' },
    { label: t('facets.source.folder'), value: 'folder' },
  ];

  const mediaOptions: PillOption[] = [
    { label: t('facets.any'), value: undefined },
    { label: t('facets.media.image'), value: 'image' },
    { label: t('facets.media.video'), value: 'video' },
    { label: t('facets.media.audio'), value: 'audio' },
    { label: t('facets.media.document'), value: 'document' },
  ];

  const dirOptions: PillOption[] = [
    { label: t('facets.all'), value: undefined },
    { label: t('facets.received'), value: 'false' },
    { label: t('facets.sent'), value: 'true' },
  ];

  return (
    <div
      data-testid="search-facets-bar"
      className="shrink-0 flex flex-wrap items-center gap-x-4 gap-y-2 border-b border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900/60 px-3 py-2"
    >
      {accounts.length > 0 && (
        <FacetRow
          label={t('facets.account')}
          options={accountOptions}
          current={filters.account}
          onSelect={(val) => onChange({ account: val, chat_id: undefined })}
        />
      )}
      <FacetRow
        label={t('facets.source')}
        options={sourceOptions}
        current={filters.source}
        onSelect={(val) => onChange({ source: val, chat_id: undefined })}
      />
      <FacetRow
        label={t('facets.media')}
        options={mediaOptions}
        current={filters.media_type}
        onSelect={(val) =>
          onChange({ media_type: val, has_media: val ? true : undefined })
        }
      />
      <FacetRow
        label={t('facets.direction')}
        options={dirOptions}
        current={filters.is_from_me === undefined ? undefined : String(filters.is_from_me)}
        onSelect={(val) =>
          onChange({ is_from_me: val === undefined ? undefined : val === 'true' })
        }
      />
      <DateRangeRow from={filters.from_date} to={filters.to_date} onChange={onChange} />
    </div>
  );
}

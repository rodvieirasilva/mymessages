import { X } from 'lucide-react';
import type { SearchFilters } from '../../types';
import { useI18n } from '../../i18n';

export interface ActiveFiltersProps {
  filters: SearchFilters;
  chatLabel?: string;
  senderLabel?: string;
  onChange: (patch: Partial<SearchFilters>) => void;
}

export function ActiveFilters({ filters, chatLabel, senderLabel, onChange }: ActiveFiltersProps) {
  const { t } = useI18n();
  const chips: Array<{ key: string; label: string; onClear: () => void }> = [];

  if (filters.chat_id) {
    chips.push({
      key: 'chat',
      label: t('filters.inChat', { name: chatLabel || filters.chat_id || '' }),
      onClear: () => onChange({ chat_id: undefined }),
    });
  }
  if (filters.sender_id) {
    chips.push({
      key: 'sender',
      label: t('filters.from', { name: senderLabel || filters.sender_id || '' }),
      onClear: () => onChange({ sender_id: undefined }),
    });
  }
  if (filters.source) {
    chips.push({
      key: 'source',
      label: t('filters.source', { source: filters.source }),
      onClear: () => onChange({ source: undefined }),
    });
  }
  if (filters.media_type) {
    chips.push({
      key: 'media',
      label: `Media: ${filters.media_type}`,
      onClear: () => onChange({ media_type: undefined, has_media: undefined }),
    });
  }
  if (filters.is_from_me !== undefined) {
    chips.push({
      key: 'dir',
      label: filters.is_from_me ? t('filters.sentOnly') : t('filters.receivedOnly'),
      onClear: () => onChange({ is_from_me: undefined }),
    });
  }
  if (filters.from_date || filters.to_date) {
    const range = `${filters.from_date || '…'} → ${filters.to_date || '…'}`;
    chips.push({
      key: 'date',
      label: t('filters.date', { range }),
      onClear: () => onChange({ from_date: undefined, to_date: undefined }),
    });
  }

  if (chips.length === 0) return null;

  return (
    <div className="flex flex-wrap items-center gap-1.5" data-testid="active-filters">
      {chips.map((c) => (
        <button
          key={c.key}
          type="button"
          data-testid="active-filter-chip"
          onClick={c.onClear}
          className="ui-pill-active"
        >
          <span>{c.label}</span>
          <X className="h-3 w-3" />
        </button>
      ))}
      <button
        type="button"
        data-testid="clear-all-filters-btn"
        onClick={() =>
          onChange({
            chat_id: undefined,
            sender_id: undefined,
            source: undefined,
            media_type: undefined,
            has_media: undefined,
            is_from_me: undefined,
            from_date: undefined,
            to_date: undefined,
          })
        }
        className="text-xs text-slate-500 hover:text-slate-800 dark:hover:text-slate-200 px-1.5"
      >
        {t('filters.clear')}
      </button>
    </div>
  );
}

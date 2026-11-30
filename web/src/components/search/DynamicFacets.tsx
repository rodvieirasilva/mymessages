import { SlidersHorizontal } from 'lucide-react';
import { useState } from 'react';
import type { SearchFacets, SearchFilters } from '../../types';

export interface DynamicFacetsProps {
  facets?: SearchFacets;
  filters: SearchFilters;
  onChange: (patch: Partial<SearchFilters>) => void;
}

export function DynamicFacets({ facets, filters, onChange }: DynamicFacetsProps) {
  const [mobileExpanded, setMobileExpanded] = useState(false);

  if (!facets) return null;

  const activeCount = [
    filters.chat_id,
    filters.sender_id,
    filters.source,
    filters.media_type,
    filters.is_from_me,
  ].filter((v) => v !== undefined).length;

  return (
    <div
      data-testid="dynamic-facets"
      className="border-b border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900/70 px-3 sm:px-4 py-2.5 space-y-2"
    >
      <div className="flex items-center justify-between md:hidden">
        <button
          type="button"
          onClick={() => setMobileExpanded((v) => !v)}
          data-testid="toggle-mobile-facets"
          className="ui-pill"
        >
          <SlidersHorizontal className="h-3.5 w-3.5" />
          <span>Filters{activeCount > 0 ? ` (${activeCount})` : ''}</span>
        </button>
        <span className="text-xs text-slate-500 tabular-nums">
          {facets.total_matches.toLocaleString()} matches
        </span>
      </div>

      <div className={`${mobileExpanded ? 'flex' : 'hidden md:flex'} flex-col gap-2`}>
        {facets.chats.length > 0 && (
          <div className="flex flex-wrap items-center gap-1.5">
            <span className="text-[11px] font-semibold uppercase text-slate-500">In Chat:</span>
            {facets.chats.slice(0, 8).map((c) => {
              const active = filters.chat_id === c.id;
              return (
                <button
                  key={c.id}
                  type="button"
                  data-testid={`facet-chat-${c.id}`}
                  onClick={() => onChange({ chat_id: active ? undefined : c.id })}
                  className={active ? 'ui-pill-active' : 'ui-pill'}
                >
                  <span className="truncate max-w-[140px]">{c.name || c.id}</span>
                  <span className="opacity-75 tabular-nums">({c.count})</span>
                </button>
              );
            })}
          </div>
        )}

        {facets.senders.length > 0 && (
          <div className="flex flex-wrap items-center gap-1.5">
            <span className="text-[11px] font-semibold uppercase text-slate-500">From:</span>
            {facets.senders.slice(0, 8).map((s) => {
              const active = filters.sender_id === s.id;
              return (
                <button
                  key={s.id}
                  type="button"
                  data-testid={`facet-sender-${s.id}`}
                  onClick={() => onChange({ sender_id: active ? undefined : s.id })}
                  className={active ? 'ui-pill-active' : 'ui-pill'}
                >
                  <span className="truncate max-w-[140px]">{s.name || s.remote_id}</span>
                  <span className="opacity-75 tabular-nums">({s.count})</span>
                </button>
              );
            })}
          </div>
        )}

        <div className="flex flex-wrap items-center gap-1.5">
          {facets.sources.map((src) => {
            const active = filters.source === src.value;
            return (
              <button
                key={src.value}
                type="button"
                data-testid={`facet-source-${src.value}`}
                onClick={() => onChange({ source: active ? undefined : src.value })}
                className={`${active ? 'ui-pill-active' : 'ui-pill'} capitalize`}
              >
                {src.value} ({src.count})
              </button>
            );
          })}
          {facets.media_types.map((mt) => {
            const active = filters.media_type === mt.value;
            return (
              <button
                key={mt.value}
                type="button"
                data-testid={`facet-media-${mt.value}`}
                onClick={() =>
                  onChange({
                    media_type: active ? undefined : mt.value,
                    has_media: active ? undefined : true,
                  })
                }
                className={`${active ? 'ui-pill-active' : 'ui-pill'} capitalize`}
              >
                {mt.value} ({mt.count})
              </button>
            );
          })}
          <button
            type="button"
            data-testid="facet-dir-sent"
            onClick={() =>
              onChange({ is_from_me: filters.is_from_me === true ? undefined : true })
            }
            className={filters.is_from_me === true ? 'ui-pill-active' : 'ui-pill'}
          >
            Sent ({facets.directions.sent})
          </button>
          <button
            type="button"
            data-testid="facet-dir-received"
            onClick={() =>
              onChange({ is_from_me: filters.is_from_me === false ? undefined : false })
            }
            className={filters.is_from_me === false ? 'ui-pill-active' : 'ui-pill'}
          >
            Received ({facets.directions.received})
          </button>
        </div>
      </div>
    </div>
  );
}

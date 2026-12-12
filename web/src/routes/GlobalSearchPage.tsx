import { useQuery } from '@tanstack/react-query';
import { MessageSquare, Search, Sparkles, Users } from 'lucide-react';
import { fetchGlobalSearch, fetchSearchFacets } from '../api';
import { queryKeys } from '../api/queries';
import { PageHeader } from '../components/layout/PageHeader';
import { MessageCard } from '../components/MessageCard';
import { ActiveFilters } from '../components/search/ActiveFilters';
import { DynamicFacets } from '../components/search/DynamicFacets';
import { SpaLink } from '../components/ui/SpaLink';
import { EmptyState, ErrorState, LoadingSpinner } from '../components/ui/States';
import type { SearchFilters, SearchMode } from '../types';
import { useI18n } from '../i18n';

export type SearchTab = 'all' | 'messages' | 'chats' | 'people';

export interface GlobalSearchPageProps {
  filters: SearchFilters;
  tab: SearchTab;
  onTabChange: (tab: SearchTab) => void;
  onFiltersChange: (patch: Partial<SearchFilters>) => void;
}

export function GlobalSearchPage({
  filters,
  tab,
  onTabChange,
  onFiltersChange,
}: GlobalSearchPageProps) {
  const { t } = useI18n();
  const hasCriteria =
    Boolean(filters.query.trim()) ||
    Boolean(filters.source) ||
    Boolean(filters.chat_id) ||
    Boolean(filters.sender_id) ||
    Boolean(filters.media_type) ||
    Boolean(filters.from_date) ||
    Boolean(filters.to_date) ||
    filters.has_media !== undefined ||
    filters.is_from_me !== undefined;

  const globalQuery = useQuery({
    queryKey: queryKeys.searchGlobal(filters, tab === 'all' ? 8 : 40),
    queryFn: ({ signal }) => fetchGlobalSearch(filters, tab === 'all' ? 8 : 40, signal, true),
    enabled: hasCriteria,
  });

  const facetsQuery = useQuery({
    queryKey: queryKeys.searchFacets(filters),
    queryFn: ({ signal }) => fetchSearchFacets(filters, signal),
    enabled: hasCriteria && Boolean(globalQuery.data) && globalQuery.data?.facets === undefined,
  });

  const data = globalQuery.data;
  const facets = data?.facets ?? facetsQuery.data;
  const activeChatLabel = facets?.chats.find((c) => c.id === filters.chat_id)?.name ?? undefined;
  const activeSenderLabel =
    facets?.senders.find((s) => s.id === filters.sender_id)?.name ?? undefined;

  const matchCountLabel =
    facets?.total_matches != null
      ? `${facets.total_matches.toLocaleString()}${facets.total_matches >= 2000 ? '+' : ''}`
      : undefined;

  const tabs: Array<{ id: SearchTab; label: string; countLabel?: string }> = [
    { id: 'all', label: t('common.all') },
    { id: 'messages', label: t('common.messages'), countLabel: matchCountLabel },
    { id: 'chats', label: t('common.chats'), countLabel: data?.chats.length != null ? data.chats.length.toLocaleString() : undefined },
    { id: 'people', label: t('common.people'), countLabel: data?.people.length != null ? data.people.length.toLocaleString() : undefined },
  ];

  const activeMode: SearchMode = filters.mode ?? 'keyword';
  const modes: Array<{ id: SearchMode; label: string }> = [
    { id: 'keyword', label: t('search.mode.keyword') },
    { id: 'hybrid', label: t('search.mode.hybrid') },
    { id: 'semantic', label: t('search.mode.semantic') },
  ];

  return (
    <div data-testid="global-search-page" className="ui-page">
      <PageHeader
        icon={<Search className="h-4 w-4" />}
        title={t('search.title')}
        subtitle={filters.query.trim() ? t('search.resultsFor', { query: filters.query.trim() }) : t('search.subtitle')}
        badge={matchCountLabel ? `${matchCountLabel} matches` : null}
        actions={
          <fieldset aria-label={t('search.modeAria')} className="flex items-center gap-1 border-0 p-0 m-0">
            {modes.map((m) => (
              <button
                key={m.id}
                type="button"
                data-testid={`search-mode-${m.id}`}
                aria-pressed={activeMode === m.id}
                onClick={() => onFiltersChange({ mode: m.id === 'keyword' ? undefined : m.id })}
                className={activeMode === m.id ? 'ui-pill-active' : 'ui-pill'}
              >
                {m.id !== 'keyword' && <Sparkles className="h-3 w-3" />}
                {m.label}
              </button>
            ))}
          </fieldset>
        }
      />
      <div
        role="tablist"
        aria-label={t('search.categories')}
        className="shrink-0 bg-white dark:bg-slate-900 border-b border-slate-200 dark:border-slate-800 px-3 sm:px-4 flex items-center gap-2 overflow-x-auto no-scrollbar"
      >
        {tabs.map((t) => (
          <button
            key={t.id}
            type="button"
            role="tab"
            aria-selected={tab === t.id}
            data-testid={`search-tab-${t.id}`}
            onClick={() => onTabChange(t.id)}
            className={`px-3 py-2.5 text-xs sm:text-sm font-medium border-b-2 transition-colors whitespace-nowrap ${
              tab === t.id
                ? 'border-blue-600 text-blue-600 dark:text-blue-400'
                : 'border-transparent text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-white'
            }`}
          >
            {t.label}
            {t.countLabel !== undefined ? ` (${t.countLabel})` : ''}
          </button>
        ))}
      </div>

      <DynamicFacets facets={facets} filters={filters} onChange={onFiltersChange} />

      <div className="px-3 sm:px-4 pt-2.5">
        <ActiveFilters
          filters={filters}
          chatLabel={activeChatLabel}
          senderLabel={activeSenderLabel}
          onChange={onFiltersChange}
        />
      </div>

      <div className="flex-1 min-h-0 overflow-y-auto custom-scroll p-3 sm:p-5 space-y-6">
        {!hasCriteria ? (
          <EmptyState
            testId="search-prompt-state"
            icon={<Search className="h-10 w-10" />}
            title={t('search.prompt.title')}
            subtitle={t('search.prompt.subtitle')}
          />
        ) : globalQuery.isLoading ? (
          <LoadingSpinner label={t('search.loading')} />
        ) : globalQuery.isError ? (
          <ErrorState
            testId="search-error-state"
            message={
              globalQuery.error instanceof Error
                ? globalQuery.error.message
                : t('search.failed')
            }
            onRetry={() => void globalQuery.refetch()}
          />
        ) : !data || (data.people.length === 0 && data.chats.length === 0 && data.messages.length === 0) ? (
          <EmptyState
            testId="search-empty-state"
            icon={<Search className="h-10 w-10" />}
            title={t('search.empty.title')}
            subtitle={t('search.empty.subtitle')}
          />
        ) : (
          <>
            {(tab === 'all' || tab === 'people') && data.people.length > 0 && (
              <section className="space-y-2">
                <div className="flex items-center justify-between">
                  <h2 className="text-xs font-semibold uppercase tracking-wider text-slate-500 flex items-center gap-1.5">
                    <Users className="h-3.5 w-3.5" /> People
                  </h2>
                  {tab === 'all' && (
                    <button type="button" onClick={() => onTabChange('people')} className="text-xs text-blue-500 hover:underline">
                      See all →
                    </button>
                  )}
                </div>
                <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2.5">
                  {data.people.map((p) => (
                    <SpaLink
                      key={p.id}
                      href={`/people/${encodeURIComponent(p.id)}${filters.account ? `?account=${encodeURIComponent(filters.account)}` : ''}`}
                      data-testid={`search-person-${p.id}`}
                      className="ui-card p-3 flex items-center justify-between hover:border-blue-500 transition-colors"
                    >
                      <div className="min-w-0 pr-2">
                        <div className="text-sm font-medium text-slate-900 dark:text-white truncate">
                          {p.display_name || p.remote_id}
                        </div>
                        <div className="text-xs text-slate-500 truncate">{p.chat_count} chats</div>
                      </div>
                      <span className="text-xs font-semibold text-indigo-500 shrink-0">
                        {p.total_messages.toLocaleString()} msgs
                      </span>
                    </SpaLink>
                  ))}
                </div>
              </section>
            )}

            {(tab === 'all' || tab === 'chats') && data.chats.length > 0 && (
              <section className="space-y-2">
                <div className="flex items-center justify-between">
                  <h2 className="text-xs font-semibold uppercase tracking-wider text-slate-500 flex items-center gap-1.5">
                    <MessageSquare className="h-3.5 w-3.5" /> Chats
                  </h2>
                  {tab === 'all' && (
                    <button type="button" onClick={() => onTabChange('chats')} className="text-xs text-blue-500 hover:underline">
                      See all →
                    </button>
                  )}
                </div>
                <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2.5">
                  {data.chats.map((c) => (
                    <SpaLink
                      key={c.id}
                      href={`/chats/${encodeURIComponent(c.id)}`}
                      data-testid={`search-chat-${c.id}`}
                      className="ui-card p-3 flex items-center justify-between hover:border-blue-500 transition-colors"
                    >
                      <div className="min-w-0 pr-2">
                        <div className="text-sm font-medium text-slate-900 dark:text-white truncate">
                          {c.name || c.remote_id}
                        </div>
                        <div className="text-xs text-slate-500 truncate capitalize">{c.source_id}</div>
                      </div>
                      <span className="text-xs font-semibold text-blue-500 shrink-0">
                        {c.message_count.toLocaleString()} msgs
                      </span>
                    </SpaLink>
                  ))}
                </div>
              </section>
            )}

            {(tab === 'all' || tab === 'messages') && data.messages.length > 0 && (
              <section className="space-y-2.5 flex flex-col">
                <h2 className="text-xs font-semibold uppercase tracking-wider text-slate-500">
                  Messages
                </h2>
                <div className="flex flex-col gap-2.5">
                  {data.messages.map((m) => (
                    <MessageCard key={m.id} msg={m} />
                  ))}
                </div>
              </section>
            )}
          </>
        )}
      </div>
    </div>
  );
}

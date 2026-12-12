import { Loader2 } from 'lucide-react';
import type { UIEvent } from 'react';
import type { PersonSummary } from '../../types';
import { useI18n } from '../../i18n';

export interface PeopleListProps {
  people: PersonSummary[];
  total: number | null;
  selectedId: string | null;
  hasNextPage: boolean;
  isFetchingNextPage: boolean;
  onSelect: (id: string) => void;
  onLoadMore: () => void;
}

export function PeopleList({
  people,
  total,
  selectedId,
  hasNextPage,
  isFetchingNextPage,
  onSelect,
  onLoadMore,
}: PeopleListProps) {
  const { t } = useI18n();
  const handleScroll = (e: UIEvent<HTMLDivElement>) => {
    const el = e.currentTarget;
    if (
      hasNextPage &&
      !isFetchingNextPage &&
      el.scrollHeight - el.scrollTop - el.clientHeight < 120
    ) {
      onLoadMore();
    }
  };

  const countLabel =
    total !== null ? `${people.length.toLocaleString()} / ${total.toLocaleString()}` : people.length.toLocaleString();

  return (
    <div
      className={`ui-card overflow-hidden flex-col min-h-0 ${
        selectedId ? 'hidden lg:flex' : 'flex'
      }`}
    >
      <div data-testid="people-count-header" className="ui-card-header">
        Contacts ({countLabel})
      </div>
      <div
        data-testid="people-list"
        onScroll={handleScroll}
        className="divide-y divide-slate-100 dark:divide-slate-800/80 flex-1 min-h-0 overflow-y-auto custom-scroll"
      >
        {people.map((p) => (
          <button
            key={p.id}
            type="button"
            data-testid={`person-item-${p.id}`}
            onClick={() => onSelect(p.id)}
            className={`w-full text-left px-4 py-3 min-h-[48px] flex items-center justify-between transition-colors ${
              selectedId === p.id
                ? 'bg-indigo-50 dark:bg-indigo-950/40'
                : 'hover:bg-slate-50 dark:hover:bg-slate-800/40'
            }`}
          >
            <div className="min-w-0 pr-3">
              <div className="text-sm font-medium text-slate-900 dark:text-slate-100 truncate">
                {p.display_name || p.remote_id}
              </div>
              {p.display_name && p.display_name !== p.remote_id && (
                <div className="text-xs text-slate-500 dark:text-slate-400 truncate">
                  {p.remote_id}
                </div>
              )}
            </div>
            <div className="text-right shrink-0">
              <div className="text-xs font-semibold text-indigo-600 dark:text-indigo-400">
                {p.total_messages.toLocaleString()} msgs
              </div>
              <div className="text-[11px] text-slate-500 dark:text-slate-400">
                {p.chat_count} {p.chat_count === 1 ? 'chat' : 'chats'}
              </div>
            </div>
          </button>
        ))}

        {hasNextPage && (
          <div className="p-3 flex justify-center">
            <button
              type="button"
              data-testid="people-load-more"
              disabled={isFetchingNextPage}
              onClick={onLoadMore}
              className="ui-btn-ghost text-xs min-h-[36px]"
            >
              {isFetchingNextPage && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
              {isFetchingNextPage ? t('chats.loadingMore') : t('people.loadMore')}
            </button>
          </div>
        )}
      </div>
    </div>
  );
}

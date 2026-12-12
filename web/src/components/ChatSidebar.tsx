import { Link } from '@tanstack/react-router';
import { Loader2, RefreshCw, Search, X } from 'lucide-react';
import type { UIEvent } from 'react';
import { formatDate } from '../lib/format';
import type { ChatSummary } from '../types';
import { useI18n } from '../i18n';

export interface ChatSidebarProps {
  chats: ChatSummary[];
  totalChats?: number | null;
  hasNextPage?: boolean;
  isFetchingNextPage?: boolean;
  onLoadMore?: () => void;
  isLoading: boolean;
  isError: boolean;
  onRetry: () => void;
  activeChatId?: string;
  chatFilter: string;
  onChatFilterChange: (val: string) => void;
  mobileOpen: boolean;
  onCloseMobile: () => void;
  forceVisible?: boolean;
}

export function ChatSidebar({
  chats,
  totalChats = null,
  hasNextPage = false,
  isFetchingNextPage = false,
  onLoadMore,
  isLoading,
  isError,
  onRetry,
  activeChatId,
  chatFilter,
  onChatFilterChange,
  mobileOpen,
  onCloseMobile,
  forceVisible = false,
}: ChatSidebarProps) {  const { t } = useI18n();

  const handleScroll = (e: UIEvent<HTMLDivElement>) => {
    if (!hasNextPage || isFetchingNextPage || !onLoadMore) return;
    const el = e.currentTarget;
    if (el.scrollHeight - el.scrollTop - el.clientHeight < 120) {
      onLoadMore();
    }
  };
  const countLabel =
    totalChats !== null
      ? `(${chats.length.toLocaleString()} / ${totalChats.toLocaleString()})`
      : chats.length > 0
        ? `(${chats.length.toLocaleString()})`
        : '';
  return (
    <>
      {mobileOpen && !forceVisible && (
        <div
          onClick={onCloseMobile}
          className="fixed inset-0 z-30 bg-black/50 lg:hidden"
          aria-hidden="true"
        />
      )}
      <aside
        data-testid="chat-sidebar"
        className={
          forceVisible
            ? 'w-full md:w-80 shrink-0 flex flex-col min-h-0 border-r border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900'
            : `fixed inset-y-0 left-0 z-40 w-[85vw] max-w-xs lg:static lg:z-auto lg:w-80 shrink-0 flex flex-col min-h-0 border-r border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 transition-transform duration-200 ${
                mobileOpen ? 'translate-x-0' : '-translate-x-full lg:translate-x-0'
              }`
        }
      >
        <div className="shrink-0 flex items-center justify-between border-b border-slate-200 dark:border-slate-800 px-4 py-3">
          <h2 data-testid="sidebar-header" className="text-sm font-semibold text-slate-900 dark:text-slate-100">
            {t('chats.header', { count: countLabel })}
          </h2>
          <button
            type="button"
            onClick={onCloseMobile}
            aria-label={t('chats.close')}
            className="lg:hidden rounded-md p-1 text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="shrink-0 border-b border-slate-200 dark:border-slate-800 p-2.5">
          <div className="relative">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 h-3.5 w-3.5 text-slate-400" />
            <input
              type="text"
              value={chatFilter}
              onChange={(e) => onChatFilterChange(e.target.value)}
              data-testid="chat-search-input"
              placeholder={t('chats.filterPlaceholder')}
              className="w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-950 pl-8 pr-7 py-1.5 text-xs text-slate-900 dark:text-slate-100 placeholder:text-slate-400 focus:border-blue-500 focus:outline-none"
            />
            {chatFilter && (
              <button
                type="button"
                onClick={() => onChatFilterChange('')}
                data-testid="clear-chat-filter-button"
                aria-label={t('chats.clearFilter')}
                className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-0.5 text-slate-400 hover:text-slate-600 dark:hover:text-slate-200"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            )}
          </div>
        </div>

        <div
          data-testid="chat-list"
          onScroll={handleScroll}
          className="flex-1 min-h-0 overflow-y-auto custom-scroll divide-y divide-slate-100 dark:divide-slate-800/80"
        >
          {isLoading ? (
            <div className="p-4 space-y-3" data-testid="chat-list-loading">
              {[1, 2, 3, 4, 5].map((i) => (
                <div key={i} className="animate-pulse space-y-1.5">
                  <div className="h-4 w-2/3 rounded bg-slate-200 dark:bg-slate-800" />
                  <div className="h-3 w-1/2 rounded bg-slate-200/70 dark:bg-slate-800/70" />
                </div>
              ))}
            </div>
          ) : isError ? (
            <div className="p-4 text-center space-y-2" data-testid="chat-list-error">
              <p className="text-xs text-red-500">{t('chats.failed')}</p>
              <button
                type="button"
                onClick={onRetry}
                className="inline-flex items-center gap-1 rounded-lg bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-500"
              >
                <RefreshCw className="h-3.5 w-3.5" /> {t('states.retry')}
              </button>
            </div>
          ) : chats.length === 0 ? (
            <div className="p-6 text-center text-xs text-slate-500 dark:text-slate-400" data-testid="chat-list-empty">
              {t('chats.empty')}
            </div>
          ) : (
            chats.map((chat) => {
              const isActive = chat.id === activeChatId;
              const badge =
                chat.source_id === 'sms' ? 'SMS' : chat.source_id === 'telegram' ? 'TG' : null;
              return (
                <Link
                  key={chat.id}
                  to="/chats/$chatId"
                  params={{ chatId: chat.id }}
                  onClick={onCloseMobile}
                  data-testid="chat-item"
                  className={`block px-4 py-3 transition-colors ${
                    isActive
                      ? 'bg-blue-50 dark:bg-blue-950/60 border-l-2 border-l-blue-500'
                      : 'hover:bg-slate-50 dark:hover:bg-slate-800/60'
                  }`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="truncate text-sm font-medium text-slate-900 dark:text-slate-100">
                      {chat.name || chat.remote_id}
                    </span>
                    {badge && (
                      <span
                        data-testid="chat-source-badge"
                        className="shrink-0 rounded bg-blue-500/15 px-1.5 py-0.5 text-[10px] font-bold uppercase text-blue-600 dark:text-blue-300"
                      >
                        {badge}
                      </span>
                    )}
                  </div>
                  <div className="mt-1 flex items-center justify-between gap-2 text-xs text-slate-500 dark:text-slate-400">
                    <span className="truncate">
                      {chat.last_message || (chat.last_timestamp ? formatDate(chat.last_timestamp) : chat.remote_id)}
                    </span>
                    <span className="shrink-0 tabular-nums">{chat.message_count.toLocaleString()}</span>
                  </div>
                </Link>
              );
            })
          )}
          {hasNextPage && onLoadMore && (
            <div className="p-3 flex justify-center">
              <button
                type="button"
                data-testid="chats-load-more"
                disabled={isFetchingNextPage}
                onClick={onLoadMore}
                className="ui-btn-ghost text-xs min-h-[34px]"
              >
                {isFetchingNextPage && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                {isFetchingNextPage ? t('chats.loadingMore') : t('chats.loadMore')}
              </button>
            </div>
          )}
        </div>
      </aside>
    </>
  );
}

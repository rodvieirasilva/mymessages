import { useInfiniteQuery } from '@tanstack/react-query';
import { Loader2 } from 'lucide-react';
import { searchMessages } from '../api';
import { queryKeys } from '../api/queries';
import { ChatThread } from '../components/chat/ChatThread';
import { MessageCard } from '../components/MessageCard';
import { EmptyState, ErrorState, LoadingSpinner } from '../components/ui/States';
import type { ChatSummary, SearchFilters } from '../types';

const PAGE_SIZE = 50;

export interface MessagesPageProps {
  chatId?: string;
  activeChat?: ChatSummary;
  filters: SearchFilters;
  anchorTs?: number;
  highlightMsgId?: string;
  onBack?: () => void;
}

export function MessagesPage({
  chatId,
  activeChat,
  filters,
  anchorTs,
  highlightMsgId,
  onBack,
}: MessagesPageProps) {
  const hasSearch =
    Boolean(filters.query.trim()) ||
    Boolean(filters.source) ||
    Boolean(filters.account) ||
    Boolean(filters.sender_id) ||
    Boolean(filters.media_type) ||
    filters.has_media !== undefined ||
    filters.is_from_me !== undefined;

  const searchQuery = useInfiniteQuery({
    queryKey: queryKeys.search(filters),
    initialPageParam: 0,
    queryFn: ({ pageParam, signal }) => searchMessages(filters, signal, PAGE_SIZE, pageParam),
    getNextPageParam: (lastPage, allPages) =>
      lastPage.length === PAGE_SIZE ? allPages.length * PAGE_SIZE : undefined,
    enabled: !chatId,
    retry: 2,
  });

  if (chatId) {
    return (
      <ChatThread
        chatId={chatId}
        activeChat={activeChat}
        anchorTs={anchorTs}
        highlightMsgId={highlightMsgId}
        onBack={onBack}
      />
    );
  }

  const messages = searchQuery.data?.pages.flat() ?? [];
  const headerTitle = hasSearch
    ? `Search Results (${searchQuery.isLoading ? '...' : messages.length}${searchQuery.hasNextPage ? '+' : ''})`
    : `Recent Messages (${searchQuery.isLoading ? '...' : messages.length}${searchQuery.hasNextPage ? '+' : ''})`;

  return (
    <div className="flex-1 flex flex-col min-h-0 overflow-hidden bg-slate-100 dark:bg-slate-950">
      <div
        data-testid="content-header"
        className="shrink-0 border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 px-4 py-2.5 text-sm font-semibold text-slate-900 dark:text-white"
      >
        {headerTitle}
      </div>

      <div
        data-testid="messages-container"
        className="flex-1 min-h-0 overflow-y-auto custom-scroll p-3 sm:p-5 flex flex-col gap-2.5"
      >
        {searchQuery.isLoading ? (
          <LoadingSpinner label={hasSearch ? 'Searching vault...' : 'Loading recent messages...'} />
        ) : searchQuery.isError ? (
          <ErrorState message="Search failed." onRetry={() => void searchQuery.refetch()} />
        ) : messages.length === 0 ? (
          <EmptyState
            testId="empty-state"
            title={
              hasSearch
                ? 'No messages matched your search criteria.'
                : 'No messages stored in this vault yet.'
            }
          />
        ) : (
          <>
            {messages.map((msg) => (
              <MessageCard key={msg.id} msg={msg} />
            ))}
            {searchQuery.hasNextPage && (
              <div className="pt-2 pb-4 flex justify-center">
                <button
                  type="button"
                  data-testid="load-more-messages"
                  disabled={searchQuery.isFetchingNextPage}
                  onClick={() => void searchQuery.fetchNextPage()}
                  className="ui-btn-secondary px-4 py-2 text-xs font-semibold flex items-center gap-2"
                >
                  {searchQuery.isFetchingNextPage && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                  {searchQuery.isFetchingNextPage ? 'Loading more...' : 'Load more messages'}
                </button>
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
}

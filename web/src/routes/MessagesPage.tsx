import { useInfiniteQuery } from '@tanstack/react-query';
import { Loader2, MessageSquare } from 'lucide-react';
import { searchMessages } from '../api';
import { queryKeys } from '../api/queries';
import { ChatThread } from '../components/chat/ChatThread';
import { PageHeader } from '../components/layout/PageHeader';
import { MessageCard } from '../components/MessageCard';
import { EmptyState, ErrorState, LoadingSpinner } from '../components/ui/States';
import { useI18n } from '../i18n';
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
  const { t } = useI18n();
  const hasSearch =
    Boolean(filters.query.trim()) ||
    Boolean(filters.source) ||
    Boolean(filters.account) ||
    Boolean(filters.sender_id) ||
    Boolean(filters.media_type) ||
    Boolean(filters.from_date) ||
    Boolean(filters.to_date) ||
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
  const countBadge = searchQuery.isLoading
    ? '...'
    : `${messages.length}${searchQuery.hasNextPage ? '+' : ''}`;

  return (
    <div className="ui-page">
      <PageHeader
        testId="content-header"
        icon={<MessageSquare className="h-4 w-4" />}
        title={t('page.messages')}
        subtitle={hasSearch ? t('messages.filteredSubtitle') : t('messages.recentSubtitle')}
        badge={countBadge}
      />

      <div
        data-testid="messages-container"
        className="flex-1 min-h-0 overflow-y-auto custom-scroll p-3 sm:p-5 flex flex-col gap-2.5"
      >
        {searchQuery.isLoading ? (
          <LoadingSpinner label={hasSearch ? t('messages.searching') : t('messages.loadingRecent')} />
        ) : searchQuery.isError ? (
          <ErrorState message={t('messages.searchFailed')} onRetry={() => void searchQuery.refetch()} />
        ) : messages.length === 0 ? (
          <EmptyState
            testId="empty-state"
            title={
              hasSearch ? t('messages.emptyFiltered') : t('messages.emptyVault')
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
                  {searchQuery.isFetchingNextPage ? t('messages.loadingMore') : t('messages.loadMore')}
                </button>
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
}

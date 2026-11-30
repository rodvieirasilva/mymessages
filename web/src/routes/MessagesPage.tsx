import { useQuery } from '@tanstack/react-query';
import { MessageSquare } from 'lucide-react';
import { searchMessages } from '../api';
import { queryKeys } from '../api/queries';
import { ChatThread } from '../components/chat/ChatThread';
import { MessageCard } from '../components/MessageCard';
import { EmptyState, ErrorState, LoadingSpinner } from '../components/ui/States';
import type { ChatSummary, SearchFilters } from '../types';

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

  const searchQuery = useQuery({
    queryKey: queryKeys.search(filters),
    queryFn: ({ signal }) => searchMessages(filters, signal),
    enabled: !chatId && hasSearch,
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

  return (
    <div className="flex-1 flex flex-col min-h-0 overflow-hidden bg-slate-100 dark:bg-slate-950">
      <div
        data-testid="content-header"
        className="shrink-0 border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 px-4 py-2.5 text-sm font-semibold text-slate-900 dark:text-white"
      >
        {hasSearch ? `Search Results (${searchQuery.data?.length ?? '...'})` : 'Vault Search & Browse'}
      </div>

      <div
        data-testid="messages-container"
        className="flex-1 min-h-0 overflow-y-auto custom-scroll p-3 sm:p-5 flex flex-col gap-2.5"
      >
        {!hasSearch ? (
          <EmptyState
            testId="empty-state"
            icon={<MessageSquare className="h-12 w-12" />}
            title="Select a conversation or search"
            subtitle="Pick a chat from Conversations, or filter by account, source, media type, direction, or Lucene keywords."
          />
        ) : searchQuery.isLoading ? (
          <LoadingSpinner label="Searching vault..." />
        ) : searchQuery.isError ? (
          <ErrorState message="Search failed." onRetry={() => void searchQuery.refetch()} />
        ) : (searchQuery.data?.length ?? 0) === 0 ? (
          <EmptyState
            testId="empty-state"
            title="No messages matched your search criteria."
          />
        ) : (
          searchQuery.data!.map((msg) => <MessageCard key={msg.id} msg={msg} />)
        )}
      </div>
    </div>
  );
}

import { useInfiniteQuery, useQuery } from '@tanstack/react-query';
import { ArrowUp, Loader2, RefreshCw, Users } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { fetchChatMessages, fetchChatParticipants, searchMessages, type ChatMessagesParams } from '../api';
import { MessageCard } from '../components/MessageCard';
import type { ChatSummary, SearchFilters } from '../types';

export interface MessagesPageProps {
  chatId?: string;
  activeChat?: ChatSummary;
  filters: SearchFilters;
  anchorTs?: number;
  highlightMsgId?: string;
}

export function MessagesPage({ chatId, activeChat, filters, anchorTs, highlightMsgId }: MessagesPageProps) {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const prevChatIdRef = useRef<string | undefined>(undefined);
  const [showParticipants, setShowParticipants] = useState(false);

  const hasSearch =
    Boolean(filters.query.trim()) ||
    Boolean(filters.source) ||
    Boolean(filters.account) ||
    Boolean(filters.media_type) ||
    filters.has_media !== undefined ||
    filters.is_from_me !== undefined;

  const chatQuery = useInfiniteQuery({
    queryKey: ['chat-messages', chatId, anchorTs ?? null],
    queryFn: ({ pageParam }) => fetchChatMessages(chatId!, 50, pageParam),
    initialPageParam: (anchorTs !== undefined ? { around: anchorTs } : {}) as ChatMessagesParams,
    getNextPageParam: (lastPage) => {
      if (lastPage.length === 0) return undefined;
      if (anchorTs === undefined && lastPage.length < 50) return undefined;
      const oldest = lastPage[lastPage.length - 1];
      return oldest ? { before: oldest.timestamp } : undefined;
    },
    getPreviousPageParam: (firstPage) => {
      if (firstPage.length === 0) return undefined;
      const newest = firstPage[0];
      return newest ? { after: newest.timestamp } : undefined;
    },
    enabled: Boolean(chatId),
    retry: 2,
  });

  const searchQuery = useQuery({
    queryKey: ['search', filters],
    queryFn: ({ signal }) => searchMessages(filters, signal),
    enabled: !chatId && hasSearch,
    retry: 2,
  });

  const participantsQuery = useQuery({
    queryKey: ['chat-participants', chatId],
    queryFn: () => fetchChatParticipants(chatId!),
    enabled: Boolean(chatId),
  });

  const rawChatMessages = chatQuery.data
    ? [...chatQuery.data.pages].reverse().flatMap((page) => [...page].reverse())
    : [];
  const seenIds = new Set<string>();
  const chatMessages = rawChatMessages.filter((m) => {
    if (seenIds.has(m.id)) return false;
    seenIds.add(m.id);
    return true;
  });

  useEffect(() => {
    const key = `${chatId ?? ''}:${anchorTs ?? ''}`;
    if (chatId && key !== prevChatIdRef.current && chatMessages.length > 0) {
      prevChatIdRef.current = key;
      requestAnimationFrame(() => {
        if (!scrollRef.current) return;
        if (highlightMsgId) {
          const target = scrollRef.current.querySelector(`[data-msg-id="${CSS.escape(highlightMsgId)}"]`);
          if (target) {
            target.scrollIntoView({ block: 'center' });
            return;
          }
        }
        scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
      });
    }
  }, [chatId, anchorTs, highlightMsgId, chatMessages.length]);

  const handleScroll = () => {
    const el = scrollRef.current;
    if (!el || !chatId) return;
    if (el.scrollTop < 120 && chatQuery.hasNextPage && !chatQuery.isFetchingNextPage) {
      const prevHeight = el.scrollHeight;
      void chatQuery.fetchNextPage().then(() => {
        requestAnimationFrame(() => {
          if (scrollRef.current) {
            scrollRef.current.scrollTop = scrollRef.current.scrollHeight - prevHeight;
          }
        });
      });
    }
    const distFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
    if (distFromBottom < 120 && chatQuery.hasPreviousPage && !chatQuery.isFetchingPreviousPage) {
      void chatQuery.fetchPreviousPage();
    }
  };

  if (chatId) {
    return (
      <div className="flex-1 flex flex-col min-h-0 overflow-hidden bg-slate-100 dark:bg-slate-950">
        <div
          data-testid="content-header"
          className="shrink-0 border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 px-4 py-2.5 flex items-center justify-between gap-3"
        >
          <span className="text-sm font-semibold text-slate-900 dark:text-white truncate">
            {activeChat ? activeChat.name || activeChat.remote_id : `Chat ${chatId}`}
          </span>
          {participantsQuery.data && participantsQuery.data.length > 0 && (
            <button
              type="button"
              data-testid="chat-participants-toggle"
              onClick={() => setShowParticipants((v) => !v)}
              className="inline-flex items-center gap-1.5 rounded-full border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-300 hover:border-indigo-500"
            >
              <Users className="h-3.5 w-3.5" />
              People ({participantsQuery.data.length})
            </button>
          )}
        </div>

        {showParticipants && participantsQuery.data && (
          <div
            data-testid="chat-participants-panel"
            className="shrink-0 border-b border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900/80 px-4 py-2.5 max-h-48 overflow-y-auto custom-scroll"
          >
            <div className="flex flex-wrap gap-2">
              {participantsQuery.data.map((p) => (
                <a
                  key={p.id}
                  href={`/people?id=${encodeURIComponent(p.id)}`}
                  className="inline-flex items-center gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2.5 py-1 text-xs hover:border-indigo-500 transition-colors"
                >
                  <span className="font-medium text-slate-900 dark:text-slate-100">
                    {p.display_name || p.remote_id}
                  </span>
                  {p.display_name && p.display_name !== p.remote_id && (
                    <span className="text-slate-400 dark:text-slate-500">{p.remote_id}</span>
                  )}
                  <span className="font-semibold text-indigo-600 dark:text-indigo-400">
                    {p.message_count.toLocaleString()}
                  </span>
                </a>
              ))}
            </div>
          </div>
        )}

        <div
          ref={scrollRef}
          onScroll={handleScroll}
          data-testid="messages-container"
          className="flex-1 min-h-0 overflow-y-auto custom-scroll p-3 sm:p-5 flex flex-col gap-2.5"
        >
          {chatQuery.hasNextPage && (
            <button
              type="button"
              onClick={() => void chatQuery.fetchNextPage()}
              disabled={chatQuery.isFetchingNextPage}
              className="self-center inline-flex items-center gap-1.5 rounded-full border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 px-3 py-1 text-xs font-medium text-slate-700 dark:text-slate-300 hover:border-blue-500"
            >
              {chatQuery.isFetchingNextPage ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <ArrowUp className="h-3.5 w-3.5" />
              )}
              Load older messages
            </button>
          )}

          {chatQuery.isLoading ? (
            <div className="flex-1 flex items-center justify-center text-sm text-slate-500">
              <Loader2 className="h-5 w-5 animate-spin mr-2 text-blue-500" /> Loading messages...
            </div>
          ) : chatQuery.isError ? (
            <div className="flex-1 flex flex-col items-center justify-center gap-2 text-center">
              <p className="text-sm text-red-500">Failed to load messages.</p>
              <button
                type="button"
                onClick={() => void chatQuery.refetch()}
                className="inline-flex items-center gap-1.5 rounded-lg bg-blue-600 px-3 py-1.5 text-xs font-medium text-white"
              >
                <RefreshCw className="h-3.5 w-3.5" /> Retry
              </button>
            </div>
          ) : chatMessages.length === 0 ? (
            <div className="flex-1 flex items-center justify-center text-sm text-slate-500" data-testid="empty-state">
              No messages in this conversation.
            </div>
          ) : (
            <>
              {chatMessages.map((msg) => (
                <div
                  key={msg.id}
                  data-msg-id={msg.id}
                  className={
                    highlightMsgId === msg.id
                      ? 'flex flex-col rounded-xl ring-2 ring-indigo-500/70 ring-offset-2 dark:ring-offset-slate-950'
                      : 'contents'
                  }
                >
                  <MessageCard msg={msg} />
                </div>
              ))}
              {chatQuery.hasPreviousPage && (
                <button
                  type="button"
                  onClick={() => void chatQuery.fetchPreviousPage()}
                  disabled={chatQuery.isFetchingPreviousPage}
                  className="self-center inline-flex items-center gap-1.5 rounded-full border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 px-3 py-1 text-xs font-medium text-slate-700 dark:text-slate-300 hover:border-blue-500"
                >
                  {chatQuery.isFetchingPreviousPage && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                  Load newer messages
                </button>
              )}
            </>
          )}
        </div>
      </div>
    );
  }

  return (
    <div className="flex-1 flex flex-col min-h-0 overflow-hidden bg-slate-100 dark:bg-slate-950">
      <div
        data-testid="content-header"
        className="shrink-0 border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 px-4 py-2.5 text-sm font-semibold text-slate-900 dark:text-white"
      >
        {hasSearch ? 'Search Results' : 'All Messages'}
      </div>

      <div
        data-testid="messages-container"
        className="flex-1 min-h-0 overflow-y-auto custom-scroll p-3 sm:p-5 flex flex-col gap-2.5"
      >
        {!hasSearch ? (
          <div className="flex-1 flex items-center justify-center text-center text-sm text-slate-500 dark:text-slate-400 px-4" data-testid="empty-state">
            Use search, select a facet, or pick a conversation to view history.
          </div>
        ) : searchQuery.isLoading ? (
          <div className="flex-1 flex items-center justify-center text-sm text-slate-500">
            <Loader2 className="h-5 w-5 animate-spin mr-2 text-blue-500" /> Searching...
          </div>
        ) : searchQuery.isError ? (
          <div className="flex-1 flex flex-col items-center justify-center gap-2 text-center">
            <p className="text-sm text-red-500">Search failed.</p>
            <button
              type="button"
              onClick={() => void searchQuery.refetch()}
              className="inline-flex items-center gap-1.5 rounded-lg bg-blue-600 px-3 py-1.5 text-xs font-medium text-white"
            >
              <RefreshCw className="h-3.5 w-3.5" /> Retry
            </button>
          </div>
        ) : (searchQuery.data?.length ?? 0) === 0 ? (
          <div className="flex-1 flex items-center justify-center text-sm text-slate-500" data-testid="empty-state">
            No matching messages found.
          </div>
        ) : (
          searchQuery.data!.map((msg) => <MessageCard key={msg.id} msg={msg} />)
        )}
      </div>
    </div>
  );
}

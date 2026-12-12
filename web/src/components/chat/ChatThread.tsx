import { useInfiniteQuery, useQuery } from '@tanstack/react-query';
import { ArrowLeft, ArrowUp, Info, Loader2, Users } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import {
  fetchChatMessages,
  fetchChatParticipants,
  type ChatMessagesParams,
} from '../../api';
import { queryKeys } from '../../api/queries';
import type { ChatSummary } from '../../types';
import { MessageCard } from '../MessageCard';
import { ErrorState, LoadingSpinner } from '../ui/States';
import { ChatInfoPanel } from './info/ChatInfoPanel';
import { ParticipantsDrawer } from './ParticipantsDrawer';
import { useI18n } from '../../i18n';

export interface ChatThreadProps {
  chatId: string;
  activeChat?: ChatSummary;
  anchorTs?: number;
  highlightMsgId?: string;
  onBack?: () => void;
}

export function ChatThread({
  chatId,
  activeChat,
  anchorTs,
  highlightMsgId,
  onBack,
}: ChatThreadProps) {
  const { t } = useI18n();
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const prevKeyRef = useRef<string | undefined>(undefined);
  const [showParticipants, setShowParticipants] = useState(false);
  const [showInfo, setShowInfo] = useState(
    () => typeof window !== 'undefined' && new URLSearchParams(window.location.search).get('info') === '1',
  );

  const chatQuery = useInfiniteQuery({
    queryKey: queryKeys.chatMessages(chatId, anchorTs),
    queryFn: ({ pageParam, signal }) => fetchChatMessages(chatId, 50, pageParam, signal),
    initialPageParam: (anchorTs !== undefined ? { around: anchorTs } : {}) as ChatMessagesParams,
    staleTime: 60_000,
    getNextPageParam: (lastPage) => {
      if (lastPage.length === 0) return undefined;
      if (anchorTs === undefined && lastPage.length < 50) return undefined;
      const oldest = lastPage[lastPage.length - 1];
      return oldest ? { before: oldest.timestamp } : undefined;
    },
    getPreviousPageParam: (firstPage, _allPages, firstPageParam) => {
      if (anchorTs === undefined) return undefined;
      if (firstPage.length === 0) return undefined;
      if (firstPageParam?.after !== undefined && firstPage.length < 50) return undefined;
      const newest = firstPage[0];
      return newest ? { after: newest.timestamp } : undefined;
    },
    retry: 1,
  });

  useEffect(() => {
    if (chatId) setShowParticipants(false);
  }, [chatId]);

  const participantsQuery = useQuery({
    queryKey: queryKeys.chatParticipants(chatId),
    queryFn: ({ signal }) => fetchChatParticipants(chatId, signal),
    enabled: showParticipants,
    staleTime: 60_000,
    retry: 1,
  });

  const rawMessages = chatQuery.data
    ? [...chatQuery.data.pages].reverse().flatMap((page) => [...page].reverse())
    : [];
  const seen = new Set<string>();
  const messages = rawMessages.filter((m) => {
    if (seen.has(m.id)) return false;
    seen.add(m.id);
    return true;
  });

  useEffect(() => {
    const key = `${chatId}:${anchorTs ?? ''}`;
    if (key !== prevKeyRef.current && messages.length > 0) {
      prevKeyRef.current = key;
      requestAnimationFrame(() => {
        if (!scrollRef.current) return;
        if (highlightMsgId) {
          const el = scrollRef.current.querySelector(
            `[data-msg-id="${CSS.escape(highlightMsgId)}"]`,
          );
          if (el) {
            el.scrollIntoView({ block: 'center' });
            return;
          }
        }
        scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
      });
    }
  }, [chatId, anchorTs, highlightMsgId, messages.length]);

  const handleScroll = () => {
    const el = scrollRef.current;
    if (!el) return;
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

  return (
    <div className="flex-1 flex min-h-0 overflow-hidden bg-slate-100 dark:bg-slate-950">
      <div className="flex-1 flex flex-col min-w-0 min-h-0 overflow-hidden">
      <div
        data-testid="content-header"
        className="shrink-0 border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 px-3 sm:px-4 py-2.5 flex items-center justify-between gap-2"
      >
        <div className="flex items-center gap-2 min-w-0">
          {onBack && (
            <button
              type="button"
              onClick={onBack}
              data-testid="chat-back-button"
              className="md:hidden ui-btn-ghost p-2 min-h-[38px] min-w-[38px]"
              aria-label={t('chat.back')}
            >
              <ArrowLeft className="h-4 w-4" />
            </button>
          )}
          <span className="text-sm font-semibold text-slate-900 dark:text-white truncate">
            {activeChat ? activeChat.name || activeChat.remote_id : t('chat.fallbackTitle', { id: chatId ?? '' })}
          </span>
        </div>
        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            data-testid="chat-participants-toggle"
            aria-expanded={showParticipants}
            onClick={() => setShowParticipants((v) => !v)}
            className={`${showParticipants ? 'ui-pill-active' : 'ui-pill border border-slate-300 dark:border-slate-700'} min-h-[36px]`}
          >
            <Users className="h-3.5 w-3.5" />
            <span className="hidden sm:inline">People</span>
            {participantsQuery.data ? ` (${participantsQuery.data.length})` : ''}
          </button>
          <button
            type="button"
            data-testid="chat-info-toggle"
            aria-expanded={showInfo}
            onClick={() => setShowInfo((v) => !v)}
            className={`${showInfo ? 'ui-pill-active' : 'ui-pill border border-slate-300 dark:border-slate-700'} min-h-[36px]`}
          >
            <Info className="h-3.5 w-3.5" />
            <span>{t('common.info')}</span>
          </button>
        </div>
      </div>

      <ParticipantsDrawer
        participants={participantsQuery.data ?? []}
        open={showParticipants}
      />

      <div
        ref={scrollRef}
        onScroll={handleScroll}
        data-testid="messages-container"
        className="flex-1 min-h-0 overflow-y-auto custom-scroll p-3 sm:p-5 flex flex-col gap-2.5"
      >
        {chatQuery.hasNextPage && (
          <button
            type="button"
            data-testid="load-older-btn"
            onClick={() => void chatQuery.fetchNextPage()}
            disabled={chatQuery.isFetchingNextPage}
            className="self-center ui-pill border border-slate-300 dark:border-slate-700"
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
          <LoadingSpinner label={t('chat.loading')} />
        ) : chatQuery.isError ? (
          <ErrorState message={t('chat.failed')} onRetry={() => void chatQuery.refetch()} />
        ) : messages.length === 0 ? (
          <div
            className="flex-1 flex items-center justify-center text-sm text-slate-500"
            data-testid="empty-state"
          >
            No messages in this conversation.
          </div>
        ) : (
          <>
            {messages.map((msg) => (
              <div
                key={msg.id}
                data-msg-id={msg.id}
                className={
                  highlightMsgId === msg.id
                    ? 'flex flex-col rounded-xl ring-2 ring-indigo-500/70 ring-offset-2 dark:ring-offset-slate-950'
                    : 'contents'
                }
              >
                <MessageCard msg={msg} hideViewInChat />
              </div>
            ))}
            {chatQuery.hasPreviousPage && (
              <button
                type="button"
                data-testid="load-newer-btn"
                onClick={() => void chatQuery.fetchPreviousPage()}
                disabled={chatQuery.isFetchingPreviousPage}
                className="self-center ui-pill border border-slate-300 dark:border-slate-700"
              >
                {chatQuery.isFetchingPreviousPage && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                Load newer messages
              </button>
            )}
          </>
        )}
      </div>
      </div>

      <ChatInfoPanel
        chatId={chatId}
        open={showInfo}
        onClose={() => setShowInfo(false)}
      />
    </div>
  );
}

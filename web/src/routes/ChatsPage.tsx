import { MessageSquare, MessagesSquare } from 'lucide-react';
import { useState } from 'react';
import { ChatSidebar } from '../components/ChatSidebar';
import { ChatThread } from '../components/chat/ChatThread';
import { PageHeader } from '../components/layout/PageHeader';
import { EmptyState } from '../components/ui/States';
import { navigateSpa } from '../components/ui/SpaLink';
import type { ChatSummary } from '../types';
import { useI18n } from '../i18n';

export interface ChatsPageProps {
  chats: ChatSummary[];
  totalChats?: number | null;
  hasNextPage?: boolean;
  isFetchingNextPage?: boolean;
  onLoadMore?: () => void;
  isLoading: boolean;
  isError: boolean;
  onRetry: () => void;
  chatId?: string;
  anchorTs?: number;
  highlightMsgId?: string;
  chatFilter: string;
  onChatFilterChange: (v: string) => void;
  account?: string;
}

export function ChatsPage({
  chats,
  totalChats,
  hasNextPage,
  isFetchingNextPage,
  onLoadMore,
  isLoading,
  isError,
  onRetry,
  chatId,
  anchorTs,
  highlightMsgId,
  chatFilter,
  onChatFilterChange,
  account,
}: ChatsPageProps) {  const { t } = useI18n();

  const [mobileOpen, setMobileOpen] = useState(false);
  const activeChat = chats.find((c) => c.id === chatId);
  const backHref = account ? `/chats?account=${encodeURIComponent(account)}` : '/chats';

  return (
    <div data-testid="chats-page" className="flex-1 flex flex-col min-h-0 overflow-hidden">
      <PageHeader
        icon={<MessagesSquare className="h-4 w-4" />}
        title={t('chats.pageTitle')}
        badge={totalChats != null ? totalChats.toLocaleString() : chats.length > 0 ? chats.length : null}
        subtitle={activeChat ? activeChat.name || activeChat.remote_id : t('chats.browse')}
      />
      <div className="flex-1 flex min-h-0 overflow-hidden">
      <div className={`${chatId ? 'hidden md:flex' : 'flex w-full md:w-80'} min-h-0 shrink-0`}>
        <ChatSidebar
          chats={chats}
          totalChats={totalChats}
          hasNextPage={hasNextPage}
          isFetchingNextPage={isFetchingNextPage}
          onLoadMore={onLoadMore}
          isLoading={isLoading}
          isError={isError}
          onRetry={onRetry}
          activeChatId={chatId}
          chatFilter={chatFilter}
          onChatFilterChange={onChatFilterChange}
          mobileOpen={mobileOpen}
          onCloseMobile={() => setMobileOpen(false)}
          forceVisible
        />
      </div>

      <div className={`${chatId ? 'flex' : 'hidden md:flex'} flex-1 flex-col min-w-0 min-h-0 overflow-hidden`}>
        {chatId ? (
          <ChatThread
            chatId={chatId}
            activeChat={activeChat}
            anchorTs={anchorTs}
            highlightMsgId={highlightMsgId}
            onBack={() => navigateSpa(backHref)}
          />
        ) : (
          <EmptyState
            testId="chats-empty-detail"
            icon={<MessageSquare className="h-12 w-12" />}
            title={t('chats.select.title')}
            subtitle={t('chats.select.subtitle')}
          />
        )}
      </div>
      </div>
    </div>
  );
}

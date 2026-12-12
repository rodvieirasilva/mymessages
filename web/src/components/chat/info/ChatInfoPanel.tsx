import { useQuery } from '@tanstack/react-query';
import { BarChart3, Info, Users, X } from 'lucide-react';
import { useEffect, useState } from 'react';
import { fetchChatInfo } from '../../../api';
import { queryKeys } from '../../../api/queries';
import { ErrorState, LoadingSpinner } from '../../ui/States';
import { ChatInfoActivity } from './ChatInfoActivity';
import { ChatInfoOverview } from './ChatInfoOverview';
import { ChatInfoParticipants } from './ChatInfoParticipants';
import { useI18n } from '../../../i18n';

export type ChatInfoTab = 'overview' | 'participants' | 'activity';

export interface ChatInfoPanelProps {
  chatId: string;
  open: boolean;
  initialTab?: ChatInfoTab;
  onClose: () => void;
}

export function ChatInfoPanel({
  chatId,
  open,
  initialTab = 'overview',
  onClose,
}: ChatInfoPanelProps) {  const { t } = useI18n();

  const [tab, setTab] = useState<ChatInfoTab>(initialTab);

  useEffect(() => {
    if (chatId) setTab(initialTab);
  }, [initialTab, chatId]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [open, onClose]);

  const infoQuery = useQuery({
    queryKey: queryKeys.chatInfo(chatId),
    queryFn: ({ signal }) => fetchChatInfo(chatId, signal),
    enabled: open && Boolean(chatId),
    staleTime: 60_000,
    retry: 1,
  });

  if (!open) return null;

  const tabs: { id: ChatInfoTab; label: string; icon: typeof Info }[] = [
    { id: 'overview', label: t('chatInfo.overview'), icon: Info },
    { id: 'participants', label: t('chatInfo.participantsTab'), icon: Users },
    { id: 'activity', label: t('chatInfo.activity'), icon: BarChart3 },
  ];

  return (
    <aside
      data-testid="chat-info-panel"
      aria-label={t('chatInfo.props')}
      className="fixed inset-0 z-40 lg:static lg:z-auto lg:w-96 lg:shrink-0 flex flex-col bg-white dark:bg-slate-900 border-l border-slate-200 dark:border-slate-800 shadow-2xl lg:shadow-none min-h-0"
    >
      <div className="shrink-0 flex items-center justify-between gap-2 px-4 py-3 border-b border-slate-200 dark:border-slate-800">
        <div className="min-w-0">
          <h2 className="text-sm font-semibold text-slate-900 dark:text-white truncate">
            {infoQuery.data?.name || infoQuery.data?.remote_id || t('chatInfo.title')}
          </h2>
          <p className="text-[11px] text-slate-500 dark:text-slate-400">
            Properties, participants &amp; stats
          </p>
        </div>
        <button
          type="button"
          data-testid="chat-info-close"
          onClick={onClose}
          aria-label={t('chatInfo.close')}
          className="ui-btn-ghost p-2 min-h-[36px] min-w-[36px]"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div
        role="tablist"
        aria-label={t('chatInfo.sections')}
        className="shrink-0 grid grid-cols-3 gap-1 p-2 border-b border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950/40"
      >
        {tabs.map((t) => {
          const Icon = t.icon;
          const active = tab === t.id;
          return (
            <button
              key={t.id}
              type="button"
              role="tab"
              aria-selected={active}
              data-testid={`chat-info-tab-${t.id}`}
              onClick={() => setTab(t.id)}
              className={`flex items-center justify-center gap-1.5 rounded-lg py-1.5 px-2 text-xs font-medium transition-colors ${
                active
                  ? 'bg-white dark:bg-slate-800 text-blue-600 dark:text-blue-400 shadow-sm'
                  : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
              }`}
            >
              <Icon className="h-3.5 w-3.5 shrink-0" />
              <span>{t.label}</span>
            </button>
          );
        })}
      </div>

      <div className="flex-1 min-h-0 overflow-y-auto custom-scroll p-4">
        {infoQuery.isLoading ? (
          <LoadingSpinner label={t('chatInfo.loading')} />
        ) : infoQuery.isError || !infoQuery.data ? (
          <ErrorState
            message={t('chatInfo.failed')}
            onRetry={() => void infoQuery.refetch()}
          />
        ) : tab === 'overview' ? (
          <ChatInfoOverview info={infoQuery.data} />
        ) : tab === 'participants' ? (
          <ChatInfoParticipants participants={infoQuery.data.participants} />
        ) : (
          <ChatInfoActivity info={infoQuery.data} />
        )}
      </div>
    </aside>
  );
}

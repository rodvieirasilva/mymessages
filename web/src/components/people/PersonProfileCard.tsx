import { ArrowLeft, Calendar, MessageSquare, Search } from 'lucide-react';
import type { PersonChatStat, PersonProfile, PersonSummary } from '../../types';
import { formatDate } from '../../lib/format';
import { SpaLink } from '../ui/SpaLink';
import { LoadingSpinner } from '../ui/States';
import { useI18n } from '../../i18n';

export interface PersonProfileCardProps {
  person: PersonSummary | PersonProfile;
  profile?: PersonProfile;
  chats: PersonChatStat[];
  chatsLoading: boolean;
  account?: string;
  onBack?: () => void;
}

export function PersonProfileCard({
  person,
  profile,
  chats,
  chatsLoading,
  account,
  onBack,
}: PersonProfileCardProps) {
  const { t } = useI18n();
  const info = profile ?? person;
  const searchHref = account
    ? `/search?sender_id=${encodeURIComponent(info.id)}&account=${encodeURIComponent(account)}`
    : `/search?sender_id=${encodeURIComponent(info.id)}`;

  return (
    <div data-testid="person-profile" className="flex flex-col flex-1 min-h-0">
      <div className="px-4 py-3 border-b border-slate-200 dark:border-slate-800 flex items-center justify-between gap-2">
        <div className="flex items-center gap-2 min-w-0">
          {onBack && (
            <button
              type="button"
              onClick={onBack}
              data-testid="person-back-button"
              className="lg:hidden ui-btn-ghost p-2 min-h-[38px] min-w-[38px]"
              aria-label={t('people.back')}
            >
              <ArrowLeft className="h-4 w-4" />
            </button>
          )}
          <div className="min-w-0">
            <h2 className="text-sm font-bold text-slate-900 dark:text-white truncate">
              {info.display_name || info.remote_id}
            </h2>
            {info.display_name && info.display_name !== info.remote_id && (
              <div className="text-xs text-slate-500 dark:text-slate-400 truncate">
                {info.remote_id}
              </div>
            )}
          </div>
        </div>
        <SpaLink href={searchHref} data-testid="person-search-messages" className="ui-btn-ghost text-xs shrink-0">
          <Search className="h-3.5 w-3.5" />
          <span className="hidden sm:inline">Messages</span>
        </SpaLink>
      </div>

      <div className="px-4 py-3 border-b border-slate-200 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-900/50 flex flex-wrap gap-3 text-xs">
        <span className="font-semibold text-indigo-600 dark:text-indigo-400">
          {info.total_messages.toLocaleString()} msgs
        </span>
        <span className="text-slate-600 dark:text-slate-300">
          {info.chat_count} {info.chat_count === 1 ? 'chat' : 'chats'}
        </span>
        {profile?.first_seen && profile?.last_seen && (
          <span className="inline-flex items-center gap-1 text-slate-500 dark:text-slate-400">
            <Calendar className="h-3.5 w-3.5" />
            {formatDate(profile.first_seen).slice(0, 10)} → {formatDate(profile.last_seen).slice(0, 10)}
          </span>
        )}
        {profile?.sources?.map((s) => (
          <span key={s} className="ui-pill py-0.5 text-[11px] capitalize">
            {s}
          </span>
        ))}
      </div>

      {chatsLoading ? (
        <LoadingSpinner label={t('people.loadingChats')} />
      ) : (
        <div className="divide-y divide-slate-100 dark:divide-slate-800/80 flex-1 min-h-0 overflow-y-auto custom-scroll">
          {chats.map((c) => (
            <SpaLink
              key={c.chat_id}
              href={`/chats/${encodeURIComponent(c.chat_id)}${account ? `?account=${encodeURIComponent(account)}` : ''}`}
              data-testid={`person-chat-link-${c.chat_id}`}
              className="flex items-center justify-between px-4 py-3 min-h-[48px] hover:bg-slate-50 dark:hover:bg-slate-800/40 transition-colors"
            >
              <div className="min-w-0 pr-3">
                <div className="text-sm font-medium text-slate-900 dark:text-slate-100 truncate flex items-center gap-1.5">
                  <MessageSquare className="h-3.5 w-3.5 text-slate-400 shrink-0" />
                  <span className="truncate">{c.chat_name || c.chat_id}</span>
                </div>
                <div className="text-xs text-slate-500 dark:text-slate-400">
                  {c.source} · {formatDate(c.last_message_at)}
                </div>
              </div>
              <div className="text-xs font-semibold text-indigo-600 dark:text-indigo-400 whitespace-nowrap">
                {c.message_count.toLocaleString()} msgs
              </div>
            </SpaLink>
          ))}
        </div>
      )}
    </div>
  );
}

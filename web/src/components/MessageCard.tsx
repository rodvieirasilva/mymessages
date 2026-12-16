import { EyeOff, Paperclip } from 'lucide-react';
import { getAttachmentUrl } from '../api';
import { formatDate } from '../lib/format';
import { linkify } from '../lib/linkify';
import type { ReactionInfo, SearchResult } from '../types';
import { SpaLink } from './ui/SpaLink';
import { useI18n } from '../i18n';

interface ReactionGroup {
  emoji: string;
  count: number;
  names: string[];
}

/** Group reactions by emoji like WhatsApp does (👍 2), keeping who reacted. */
function groupReactions(reactions: ReactionInfo[]): ReactionGroup[] {
  const groups = new Map<string, ReactionGroup>();
  for (const r of reactions) {
    const group = groups.get(r.reaction) ?? { emoji: r.reaction, count: 0, names: [] };
    group.count += 1;
    const who = r.sender_name || r.sender;
    if (who) group.names.push(who);
    groups.set(r.reaction, group);
  }
  return [...groups.values()];
}

export interface MessageCardProps {
  msg: SearchResult;
  hideViewInChat?: boolean;
}

export function MessageCard({ msg, hideViewInChat = false }: MessageCardProps) {

  const { t } = useI18n();
  const senderLabel = msg.is_from_me
    ? t('message.me')
    : msg.sender_name || msg.conversation_name || t('message.unknown');
  const badge =
    msg.source === 'sms' ? 'SMS' : msg.source === 'telegram' ? 'TG' : null;

  return (
    <div
      data-testid="message-card"
      className={`flex flex-col max-w-[92%] sm:max-w-[78%] rounded-xl px-3.5 py-2.5 shadow-sm border ${
        msg.is_from_me
          ? 'self-end bg-blue-100 dark:bg-blue-950/80 border-blue-200 dark:border-blue-800/70'
          : 'self-start bg-white dark:bg-slate-800/90 border-slate-200 dark:border-slate-700/70'
      }`}
    >
      <div className="flex flex-wrap items-center justify-between gap-2 mb-1 text-[11px] text-slate-500 dark:text-slate-400">
        <div className="flex items-center gap-1.5 font-semibold text-blue-600 dark:text-blue-400">
          {!msg.is_from_me && msg.sender_id ? (
            <SpaLink
              href={`/people/${encodeURIComponent(msg.sender_id)}`}
              data-testid="message-sender-link"
              className="hover:underline"
            >
              {senderLabel}
            </SpaLink>
          ) : (
            <span>{senderLabel}</span>
          )}
          {badge && (
            <span
              data-testid="source-badge"
              className="rounded bg-blue-500/15 px-1.5 py-0.2 text-[10px] font-bold uppercase text-blue-600 dark:text-blue-300"
            >
              {badge}
            </span>
          )}
        </div>
        <span data-testid="message-timestamp" className="tabular-nums">
          {formatDate(msg.timestamp)}
        </span>
      </div>

      {msg.view_once && (
        <div
          data-testid="view-once-badge"
          className="mb-1.5 inline-flex items-center gap-1 self-start rounded-md bg-amber-500/15 px-1.5 py-0.5 text-[11px] font-medium text-amber-700 dark:text-amber-300"
        >
          <EyeOff className="h-3 w-3" aria-hidden="true" />
          {t('message.viewOnceUnavailable')}
        </div>
      )}

      {msg.reply_to && (
        <div
          data-testid="message-reply"
          className="mb-1.5 rounded-md border-l-2 border-blue-500 bg-slate-100/80 px-2 py-1 text-[11px] text-slate-600 dark:bg-slate-700/60 dark:text-slate-300"
        >
          <div className="font-semibold text-blue-600 dark:text-blue-400">
            {msg.reply_to.sender_name || msg.reply_to.id}
          </div>
          <div className="line-clamp-2 break-words">{msg.reply_to.body || msg.reply_to.id}</div>
        </div>
      )}

      {msg.body && (
        <div className="text-sm text-slate-900 dark:text-slate-100 whitespace-pre-wrap break-words leading-relaxed">
          {linkify(msg.body)}
        </div>
      )}

      {msg.attachments && msg.attachments.length > 0 && (
        <div className="mt-2 flex flex-col gap-2">
          {msg.attachments.map((att) => {
            const url = getAttachmentUrl(att.id);
            if (att.media_type === 'image') {
              return (
                <a key={att.id} href={url} target="_blank" rel="noopener noreferrer">
                  <img
                    src={url}
                    alt={att.filename || 'image'}
                    loading="lazy"
                    decoding="async"
                    className="max-h-72 max-w-full rounded-lg border border-slate-200 dark:border-slate-700 object-contain"
                  />
                </a>
              );
            }
            if (att.media_type === 'audio') {
              const duration = att.duration_seconds ?? 0;
              const label = duration > 0
                ? `${Math.floor(duration / 60)}:${String(duration % 60).padStart(2, '0')}`
                : null;
              return (
                <div key={att.id} className="flex items-center gap-2">
                  <audio controls preload="metadata" src={url} className="max-w-full h-9" />
                  {label && (
                    <span data-testid="audio-duration" className="shrink-0 text-[11px] tabular-nums text-slate-500 dark:text-slate-400">
                      {label}
                    </span>
                  )}
                </div>
              );
            }
            if (att.media_type === 'video') {
              return <video key={att.id} controls preload="none" src={url} className="max-h-72 max-w-full rounded-lg" />;
            }
            return (
              <a
                key={att.id}
                href={url}
                target="_blank"
                rel="noopener noreferrer"
                className="inline-flex items-center gap-1.5 rounded-lg bg-slate-100 dark:bg-slate-900/70 px-2.5 py-1.5 text-xs font-medium text-blue-600 dark:text-blue-400 hover:underline"
              >
                <Paperclip className="h-3.5 w-3.5 shrink-0" />
                <span className="truncate">{att.filename || att.mimetype}</span>
              </a>
            );
          })}
        </div>
      )}

      {(msg.reactions?.length ?? 0) > 0 && (
        <div
          data-testid="message-reactions"
          className={`mt-1.5 flex flex-wrap gap-1 ${msg.is_from_me ? 'justify-end' : ''}`}
        >
          {groupReactions(msg.reactions ?? []).map((group) => (
            <span
              key={group.emoji}
              data-testid="reaction-chip"
              role="img"
              title={group.names.join(', ')}
              aria-label={`${group.emoji} ${group.names.join(', ')}`}
              className="inline-flex items-center gap-1 rounded-full border border-slate-200 bg-slate-100 px-1.5 py-0.5 text-[11px] dark:border-slate-600 dark:bg-slate-700/80"
            >
              <span aria-hidden="true">{group.emoji}</span>
              {group.count > 1 && <span className="font-semibold">{group.count}</span>}
            </span>
          ))}
        </div>
      )}

      {!hideViewInChat && msg.conversation_id && (
        <div className="mt-2 pt-2 border-t border-slate-100 dark:border-slate-800/80 flex items-center justify-between gap-2">
          {msg.conversation_name && (
            <SpaLink
              href={`/chats/${encodeURIComponent(msg.conversation_id)}`}
              className="text-[11px] text-slate-500 dark:text-slate-400 hover:underline truncate"
            >
              {msg.conversation_name}
            </SpaLink>
          )}
          <SpaLink
            href={`/chats/${encodeURIComponent(msg.conversation_id)}?ts=${msg.timestamp}&msg=${encodeURIComponent(msg.id)}`}
            data-testid="view-in-chat-link"
            className="ml-auto inline-flex items-center gap-1 text-xs font-medium text-indigo-600 dark:text-indigo-400 hover:text-indigo-700 dark:hover:text-indigo-300 whitespace-nowrap"
          >
            View in chat →
          </SpaLink>
        </div>
      )}
    </div>
  );
}

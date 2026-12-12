import { Paperclip } from 'lucide-react';
import { getAttachmentUrl } from '../api';
import { formatDate } from '../lib/format';
import { linkify } from '../lib/linkify';
import type { SearchResult } from '../types';
import { SpaLink } from './ui/SpaLink';
import { useI18n } from '../i18n';

export interface MessageCardProps {
  msg: SearchResult;
  hideViewInChat?: boolean;
}

export function MessageCard({ msg, hideViewInChat = false }: MessageCardProps) {  const { t } = useI18n();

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
              return <audio key={att.id} controls preload="none" src={url} className="max-w-full h-9" />;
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

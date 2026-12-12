import type { ChatInfo } from '../../../api';
import { formatDate } from '../../../lib/format';
import { Badge } from '../../ui/Badge';
import { SpaLink } from '../../ui/SpaLink';
import { useI18n } from '../../../i18n';

function Row({ label, value }: { label: string; value: React.ReactNode }) {
  return (
    <div className="flex items-start justify-between gap-3 py-1.5 text-xs border-b border-slate-100 dark:border-slate-800/70 last:border-b-0">
      <span className="text-slate-500 dark:text-slate-400 shrink-0">{label}</span>
      <span className="text-right font-medium text-slate-800 dark:text-slate-100 break-all">
        {value}
      </span>
    </div>
  );
}

export function ChatInfoOverview({ info }: { info: ChatInfo }) {
  const { t } = useI18n();
  const sentPct =
    info.total_messages > 0
      ? Math.round((info.sent_messages / info.total_messages) * 100)
      : 0;
  const createdDisplay = info.created_at
    ? info.created_at
    : info.first_message_at
      ? formatDate(info.first_message_at)
      : t('chatInfo.unknown');

  return (
    <div data-testid="chat-info-overview" className="space-y-4">
      <div className="grid grid-cols-2 gap-2.5">
        <div className="rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900/60 p-3">
          <div className="text-[11px] text-slate-500 dark:text-slate-400">Messages</div>
          <div className="text-lg font-bold text-slate-900 dark:text-white tabular-nums">
            {info.total_messages.toLocaleString()}
          </div>
          <div className="text-[11px] text-slate-500 dark:text-slate-400">
            {info.sent_messages.toLocaleString()} sent ({sentPct}%)
          </div>
        </div>
        <div className="rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900/60 p-3">
          <div className="text-[11px] text-slate-500 dark:text-slate-400">Media & Files</div>
          <div className="text-lg font-bold text-slate-900 dark:text-white tabular-nums">
            {info.total_attachments.toLocaleString()}
          </div>
          <div className="text-[11px] text-slate-500 dark:text-slate-400">
            {info.messages_with_media.toLocaleString()} msgs with media
          </div>
        </div>
        <div className="rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900/60 p-3">
          <div className="text-[11px] text-slate-500 dark:text-slate-400">Active Days</div>
          <div className="text-lg font-bold text-slate-900 dark:text-white tabular-nums">
            {info.active_days.toLocaleString()}
          </div>
          <div className="text-[11px] text-slate-500 dark:text-slate-400">
            ~{info.avg_messages_per_active_day}/day avg
          </div>
        </div>
        <div className="rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900/60 p-3">
          <div className="text-[11px] text-slate-500 dark:text-slate-400">Participants</div>
          <div className="text-lg font-bold text-slate-900 dark:text-white tabular-nums">
            {info.participants.length}
          </div>
          <div className="text-[11px] text-slate-500 dark:text-slate-400">
            {info.is_group ? t('chatInfo.groupChat') : t('chatInfo.directChat')}
          </div>
        </div>
      </div>

      <div className="rounded-lg border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/40 px-3 py-1.5">
        <Row label={t('chatInfo.type')} value={<Badge tone={info.is_group ? 'blue' : 'slate'}>{info.is_group ? t('chatInfo.group') : t('chatInfo.direct')}</Badge>} />
        <Row label={t('chatInfo.source')} value={<Badge tone="emerald">{info.source_id}</Badge>} />
        <Row
          label={t('chatInfo.account')}
          value={
            <SpaLink
              href={`/?account=${encodeURIComponent(info.account_id)}`}
              className="text-blue-600 dark:text-blue-400 hover:underline"
            >
              {info.account_alias || info.account_id}
            </SpaLink>
          }
        />
        <Row label="Remote ID" value={<span className="font-mono text-[11px]">{info.remote_id}</span>} />
        <Row label={t('chatInfo.created')} value={createdDisplay} />
        {info.first_message_at && <Row label={t('chatInfo.firstMessage')} value={formatDate(info.first_message_at)} />}
        {info.last_message_at && <Row label={t('chatInfo.lastMessage')} value={formatDate(info.last_message_at)} />}
        <Row label={t('chatInfo.historySpan')} value={t('chatInfo.days', { count: info.span_days.toLocaleString() })} />
        {info.busiest_day && (
          <Row
            label={t('chatInfo.busiestDay')}
            value={`${info.busiest_day.date} (${info.busiest_day.count.toLocaleString()} msgs)`}
          />
        )}
      </div>
    </div>
  );
}

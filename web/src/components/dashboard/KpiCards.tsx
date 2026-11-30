import { HardDrive, MessageSquare, Users } from 'lucide-react';
import type { VaultStats } from '../../api';
import { formatBytes, formatDate } from '../../lib/format';

export function KpiCards({ stats }: { stats: VaultStats }) {
  const sent = stats.sent_messages ?? 0;
  const recv = stats.received_messages ?? 0;
  const sentPct = stats.total_messages > 0 ? Math.round((sent / stats.total_messages) * 100) : 0;

  return (
    <>
      <div className="grid grid-cols-1 sm:grid-cols-3 gap-4">
        <div className="ui-card p-4">
          <div className="flex items-center gap-2 text-xs font-medium text-slate-500 dark:text-slate-400">
            <HardDrive className="h-4 w-4 text-blue-500" /> Database Size
          </div>
          <div data-testid="stat-db-size" className="mt-2 text-2xl font-bold text-slate-900 dark:text-white">
            {formatBytes(stats.db_size_bytes)}
          </div>
          <div className="mt-1 truncate text-[11px] text-slate-400" title={stats.db_path}>
            {stats.db_path}
          </div>
        </div>

        <div className="ui-card p-4">
          <div className="flex items-center gap-2 text-xs font-medium text-slate-500 dark:text-slate-400">
            <MessageSquare className="h-4 w-4 text-blue-500" /> Total Messages
          </div>
          <div
            data-testid="stat-total-messages"
            className="mt-2 text-2xl font-bold text-slate-900 dark:text-white tabular-nums"
          >
            {stats.total_messages.toLocaleString()}
          </div>
        </div>

        <div className="ui-card p-4">
          <div className="flex items-center gap-2 text-xs font-medium text-slate-500 dark:text-slate-400">
            <Users className="h-4 w-4 text-blue-500" /> Total Chats
          </div>
          <div
            data-testid="stat-total-chats"
            className="mt-2 text-2xl font-bold text-slate-900 dark:text-white tabular-nums"
          >
            {stats.total_chats.toLocaleString()}
          </div>
        </div>
      </div>

      <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
        <div className="ui-card p-5">
          <div className="text-xs font-medium text-slate-500 dark:text-slate-400 uppercase tracking-wider">
            Sent vs Received
          </div>
          <div className="mt-2 flex flex-wrap items-baseline gap-2 text-sm font-semibold">
            <span className="text-indigo-600 dark:text-indigo-400">{sent.toLocaleString()} sent</span>
            <span className="text-slate-400">/</span>
            <span className="text-emerald-600 dark:text-emerald-400">{recv.toLocaleString()} received</span>
          </div>
          {stats.total_messages > 0 && (
            <div className="mt-2.5 h-2 w-full rounded-full bg-emerald-500/25 overflow-hidden">
              <div className="h-full bg-indigo-500" style={{ width: `${sentPct}%` }} />
            </div>
          )}
        </div>

        <div className="ui-card p-5">
          <div className="text-xs font-medium text-slate-500 dark:text-slate-400 uppercase tracking-wider">
            Chats &amp; Media
          </div>
          <div className="mt-2 text-sm text-slate-700 dark:text-slate-300 space-y-1">
            <div>
              <span className="font-semibold text-slate-900 dark:text-slate-100">
                {(stats.direct_chats ?? 0).toLocaleString()}
              </span>{' '}
              direct ·{' '}
              <span className="font-semibold text-slate-900 dark:text-slate-100">
                {(stats.group_chats ?? 0).toLocaleString()}
              </span>{' '}
              groups
            </div>
            <div>
              <span className="font-semibold text-slate-900 dark:text-slate-100">
                {(stats.total_attachments ?? 0).toLocaleString()}
              </span>{' '}
              attachments ({(stats.messages_with_media ?? 0).toLocaleString()} msgs)
            </div>
          </div>
        </div>

        <div className="ui-card p-5">
          <div className="text-xs font-medium text-slate-500 dark:text-slate-400 uppercase tracking-wider">
            Timeline Span
          </div>
          <div className="mt-2 text-sm font-medium text-slate-800 dark:text-slate-200">
            {stats.oldest_timestamp && stats.newest_timestamp
              ? `${formatDate(stats.oldest_timestamp)} → ${formatDate(stats.newest_timestamp)}`
              : 'No messages'}
          </div>
        </div>
      </div>
    </>
  );
}

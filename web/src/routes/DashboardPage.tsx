import { useQuery } from '@tanstack/react-query';
import { Database, HardDrive, MessageSquare, RefreshCw, Users } from 'lucide-react';
import { fetchActivityStats, fetchStats } from '../api';
import { MonthlyActivityChart, SourceDonutChart } from '../components/DashboardCharts';
import { formatBytes, formatDate } from '../lib/format';

export function DashboardPage() {
  const { data: stats, isLoading, isError, refetch } = useQuery({
    queryKey: ['stats'],
    queryFn: () => fetchStats(),
    staleTime: 60_000,
    refetchInterval: (query) => (query.state.data?.ingestion?.active ? 5000 : false),
  });

  const activityQuery = useQuery({
    queryKey: ['stats-activity'],
    queryFn: () => fetchActivityStats({ limit: 12 }),
    staleTime: 60_000,
  });

  if (isLoading) {
    return (
      <div className="flex-1 min-h-0 overflow-y-auto custom-scroll p-4 sm:p-6" data-testid="dashboard-loading">
        <div className="mx-auto max-w-4xl animate-pulse space-y-4">
          <div className="h-8 w-48 rounded bg-slate-200 dark:bg-slate-800" />
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-4">
            {[1, 2, 3].map((i) => (
              <div key={i} className="h-28 rounded-xl bg-slate-200 dark:bg-slate-800" />
            ))}
          </div>
        </div>
      </div>
    );
  }

  if (isError || !stats) {
    return (
      <div className="flex-1 flex flex-col items-center justify-center gap-3 p-6 text-center" data-testid="dashboard-error">
        <p className="text-sm text-red-500">Failed to load vault statistics.</p>
        <button
          type="button"
          onClick={() => void refetch()}
          className="inline-flex items-center gap-1.5 rounded-lg bg-blue-600 px-4 py-2 text-sm font-medium text-white hover:bg-blue-500"
        >
          <RefreshCw className="h-4 w-4" /> Retry
        </button>
      </div>
    );
  }

  const ing = stats.ingestion;
  const pct =
    ing && ing.scanned_total > 0
      ? Math.min(100, Math.round((ing.processed / ing.scanned_total) * 100))
      : 0;

  return (
    <div
      data-testid="dashboard-view"
      className="flex-1 min-h-0 overflow-y-auto custom-scroll bg-slate-50 dark:bg-slate-950 p-4 sm:p-6"
    >
      <div className="mx-auto max-w-4xl space-y-6">
        <div className="flex flex-wrap items-baseline justify-between gap-2">
          <h1 className="text-xl font-bold text-slate-900 dark:text-white">Vault Dashboard</h1>
          <span className="text-xs text-slate-500 dark:text-slate-400">
            v{stats.version} · {stats.commit} ({stats.build_time})
          </span>
        </div>

        {ing?.active && (
          <div
            data-testid="ingestion-progress"
            className="rounded-xl border border-blue-500/50 bg-blue-500/10 p-4 space-y-2.5"
          >
            <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
              <strong className="text-blue-700 dark:text-blue-300">
                ⏳ Processing backups ({ing.phase})...
              </strong>
              <span className="text-xs font-medium text-slate-600 dark:text-slate-300 tabular-nums">
                {ing.scanned_total > 0
                  ? `${ing.processed.toLocaleString()} / ${ing.scanned_total.toLocaleString()} (${pct}%)`
                  : 'Scanning files...'}
                {' · '}+{ing.newly_indexed.toLocaleString()} new
              </span>
            </div>
            <div className="h-2 w-full overflow-hidden rounded-full bg-slate-200 dark:bg-slate-800">
              <div
                className="h-full rounded-full bg-blue-600 transition-all duration-300"
                style={{ width: `${pct}%` }}
              />
            </div>
          </div>
        )}

        <div className="grid grid-cols-1 sm:grid-cols-3 gap-4">
          <div className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-4 shadow-sm">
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

          <div className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-4 shadow-sm">
            <div className="flex items-center gap-2 text-xs font-medium text-slate-500 dark:text-slate-400">
              <MessageSquare className="h-4 w-4 text-blue-500" /> Total Messages
            </div>
            <div data-testid="stat-total-messages" className="mt-2 text-2xl font-bold text-slate-900 dark:text-white tabular-nums">
              {stats.total_messages.toLocaleString()}
            </div>
          </div>

          <div className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-4 shadow-sm">
            <div className="flex items-center gap-2 text-xs font-medium text-slate-500 dark:text-slate-400">
              <Users className="h-4 w-4 text-blue-500" /> Total Chats
            </div>
            <div data-testid="stat-total-chats" className="mt-2 text-2xl font-bold text-slate-900 dark:text-white tabular-nums">
              {stats.total_chats.toLocaleString()}
            </div>
          </div>
        </div>

        {stats.embeddings?.enabled && (
          <div data-testid="embedding-stats-card" className="rounded-xl border border-indigo-200 dark:border-indigo-900/60 bg-indigo-50/70 dark:bg-indigo-950/30 p-4 shadow-sm">
            <div className="flex flex-wrap items-center justify-between gap-2 text-xs font-medium text-indigo-800 dark:text-indigo-200">
              <span>
                Vector Embeddings ({stats.embeddings.provider} · {stats.embeddings.model} · {stats.embeddings.dimensions}d)
                {' · '}
                <a href="/embeddings" className="underline hover:text-indigo-600 dark:hover:text-indigo-100">
                  2D PCA Explorer
                </a>
              </span>
              <span className="tabular-nums font-semibold">
                {stats.embeddings.embedded_messages.toLocaleString()} / {stats.total_messages.toLocaleString()}
                {stats.total_messages > 0 && ` (${Math.min(100, Math.round((stats.embeddings.embedded_messages / stats.total_messages) * 100))}%)`}
              </span>
            </div>
            <div className="mt-2 h-2 w-full overflow-hidden rounded-full bg-indigo-200 dark:bg-indigo-900/50">
              <div
                className="h-full rounded-full bg-indigo-600 transition-all duration-300"
                style={{
                  width: `${stats.total_messages > 0 ? Math.min(100, Math.round((stats.embeddings.embedded_messages / stats.total_messages) * 100)) : 0}%`,
                }}
              />
            </div>
          </div>
        )}

        {/* Additional Stats: Attachments, Sent/Received & Timeline */}
        <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
          <div className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 shadow-sm">
            <div className="text-xs font-medium text-slate-500 dark:text-slate-400 uppercase tracking-wider">
              Sent vs Received
            </div>
            <div className="mt-2 flex items-baseline gap-2 text-sm font-semibold text-slate-900 dark:text-slate-100">
              <span className="text-indigo-600 dark:text-indigo-400">
                {(stats.sent_messages ?? 0).toLocaleString()} sent
              </span>
              <span className="text-slate-400">/</span>
              <span className="text-emerald-600 dark:text-emerald-400">
                {(stats.received_messages ?? 0).toLocaleString()} received
              </span>
            </div>
            {stats.total_messages > 0 && (
              <div className="mt-2.5 h-2 w-full rounded-full bg-emerald-500/25 overflow-hidden">
                <div
                  className="h-full bg-indigo-500"
                  style={{
                    width: `${Math.round(((stats.sent_messages ?? 0) / stats.total_messages) * 100)}%`,
                  }}
                />
              </div>
            )}
          </div>
          <div className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 shadow-sm">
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
          <div className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 shadow-sm">
            <div className="text-xs font-medium text-slate-500 dark:text-slate-400 uppercase tracking-wider">
              Timeline Span
            </div>
            <div className="mt-2 text-sm font-medium text-slate-800 dark:text-slate-200">
              {stats.oldest_timestamp && stats.newest_timestamp
                ? `${formatDate(stats.oldest_timestamp)} → ${formatDate(stats.newest_timestamp)}`
                : "No messages"}
            </div>
          </div>
        </div>

        {/* Interactive Charts */}
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
          <SourceDonutChart sources={stats.sources} />
          {activityQuery.data && <MonthlyActivityChart data={activityQuery.data} />}
        </div>

        {/* By Account / Phone & Source */}
        {stats.accounts && stats.accounts.length > 0 && (
          <div className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-hidden shadow-sm">
            <div className="px-5 py-3.5 border-b border-slate-200 dark:border-slate-800">
              <h2 className="text-sm font-semibold text-slate-800 dark:text-slate-200">
                By Account / Phone &amp; Source
              </h2>
            </div>
            <div className="overflow-x-auto">
              <table className="w-full text-left text-sm">
                <thead className="bg-slate-50 dark:bg-slate-800/50 text-xs uppercase text-slate-500 dark:text-slate-400">
                  <tr>
                    <th className="px-5 py-2.5 font-medium">Account / Phone</th>
                    <th className="px-5 py-2.5 font-medium">Source</th>
                    <th className="px-5 py-2.5 font-medium text-right">Chats</th>
                    <th className="px-5 py-2.5 font-medium text-right">Sent</th>
                    <th className="px-5 py-2.5 font-medium text-right">Received</th>
                    <th className="px-5 py-2.5 font-medium text-right">Total</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100 dark:divide-slate-800/80">
                  {stats.accounts.map((a) => (
                    <tr key={`${a.account}:${a.source}`} className="hover:bg-slate-50 dark:hover:bg-slate-800/40">
                      <td className="px-5 py-2.5 font-medium text-slate-900 dark:text-slate-100">{a.account}</td>
                      <td className="px-5 py-2.5 text-slate-600 dark:text-slate-300">{a.source}</td>
                      <td className="px-5 py-2.5 text-right tabular-nums text-slate-700 dark:text-slate-300">{a.chat_count.toLocaleString()}</td>
                      <td className="px-5 py-2.5 text-right tabular-nums text-indigo-600 dark:text-indigo-400">{a.sent_count.toLocaleString()}</td>
                      <td className="px-5 py-2.5 text-right tabular-nums text-emerald-600 dark:text-emerald-400">{a.received_count.toLocaleString()}</td>
                      <td className="px-5 py-2.5 text-right tabular-nums font-semibold text-slate-900 dark:text-slate-100">{a.total_count.toLocaleString()}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        )}

        {/* Media Types & Recent Chats */}
        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
          {stats.media_types && stats.media_types.length > 0 && (
            <div className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 shadow-sm">
              <h2 className="text-sm font-semibold text-slate-800 dark:text-slate-200 mb-3">
                Attachments by Media Type
              </h2>
              <div className="flex flex-wrap gap-2">
                {stats.media_types.map((mt) => (
                  <span
                    key={mt.media_type}
                    className="inline-flex items-center gap-1.5 rounded-full bg-slate-100 dark:bg-slate-800 px-3 py-1 text-xs font-medium text-slate-700 dark:text-slate-300"
                  >
                    <span className="capitalize">{mt.media_type}</span>
                    <span className="font-bold text-indigo-600 dark:text-indigo-400">
                      {mt.count.toLocaleString()}
                    </span>
                  </span>
                ))}
              </div>
            </div>
          )}

          {stats.recent_chats && stats.recent_chats.length > 0 && (
            <div className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-hidden shadow-sm">
              <div className="px-5 py-3.5 border-b border-slate-200 dark:border-slate-800">
                <h2 className="text-sm font-semibold text-slate-800 dark:text-slate-200">
                  Most Recent Chats
                </h2>
              </div>
              <div className="divide-y divide-slate-100 dark:divide-slate-800/80">
                {stats.recent_chats.map((c) => (
                  <a
                    key={c.id}
                    href={`/chats/${encodeURIComponent(c.id)}`}
                    className="flex items-center justify-between px-5 py-2.5 hover:bg-slate-50 dark:hover:bg-slate-800/50 transition-colors"
                  >
                    <div className="min-w-0 pr-4">
                      <div className="text-sm font-medium text-slate-900 dark:text-slate-100 truncate">
                        {c.name || c.id}
                      </div>
                      <div className="text-xs text-slate-500 dark:text-slate-400">
                        {c.source} · {formatDate(c.last_message_at)}
                      </div>
                    </div>
                    <div className="text-xs font-semibold text-slate-600 dark:text-slate-300 whitespace-nowrap">
                      {c.message_count.toLocaleString()} msgs
                    </div>
                  </a>
                ))}
              </div>
            </div>
          )}
        </div>

        {/* Top 5 Largest Chats */}
        {stats.top_chats && stats.top_chats.length > 0 && (
          <div className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-hidden shadow-sm">
            <div className="px-5 py-3.5 border-b border-slate-200 dark:border-slate-800">
              <h2 className="text-sm font-semibold text-slate-800 dark:text-slate-200">
                Top 5 Largest Chats
              </h2>
            </div>
            <div className="divide-y divide-slate-100 dark:divide-slate-800/80">
              {stats.top_chats.map((c) => (
                <a
                  key={c.id}
                  href={`/chats/${encodeURIComponent(c.id)}`}
                  className="flex items-center justify-between px-5 py-3 hover:bg-slate-50 dark:hover:bg-slate-800/50 transition-colors"
                >
                  <div className="min-w-0 pr-4">
                    <div className="text-sm font-medium text-slate-900 dark:text-slate-100 truncate">
                      {c.name || c.id}
                    </div>
                    <div className="text-xs text-slate-500 dark:text-slate-400">
                      {c.source}
                    </div>
                  </div>
                  <div className="text-sm font-semibold text-indigo-600 dark:text-indigo-400 whitespace-nowrap">
                    {c.message_count.toLocaleString()} msgs
                  </div>
                </a>
              ))}
            </div>
          </div>
        )}

        {/* Messages by Source */}
        <div className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-hidden shadow-sm">
          <div className="flex items-center gap-2 border-b border-slate-200 dark:border-slate-800 px-4 py-3">
            <Database className="h-4 w-4 text-blue-500" />
            <h2 className="text-sm font-semibold text-slate-900 dark:text-white">Messages by Source</h2>
          </div>
          <div className="overflow-x-auto">
            <table className="w-full text-left text-sm">
              <thead className="bg-slate-50 dark:bg-slate-950/60 text-xs uppercase text-slate-500 dark:text-slate-400">
                <tr>
                  <th className="px-4 py-2.5">Source</th>
                  <th className="px-4 py-2.5">Messages</th>
                  <th className="px-4 py-2.5">Chats</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-100 dark:divide-slate-800">
                {stats.sources.length === 0 ? (
                  <tr>
                    <td colSpan={3} className="px-4 py-6 text-center text-xs text-slate-500">
                      No messages indexed yet.
                    </td>
                  </tr>
                ) : (
                  stats.sources.map((s) => (
                    <tr key={s.source} className="hover:bg-slate-50 dark:hover:bg-slate-800/40">
                      <td className="px-4 py-2.5 font-medium capitalize text-slate-900 dark:text-slate-100">
                        {s.source}
                      </td>
                      <td className="px-4 py-2.5 tabular-nums text-slate-700 dark:text-slate-300">
                        {s.message_count.toLocaleString()}
                      </td>
                      <td className="px-4 py-2.5 tabular-nums text-slate-700 dark:text-slate-300">
                        {s.chat_count.toLocaleString()}
                      </td>
                    </tr>
                  ))
                )}
              </tbody>
            </table>
          </div>
        </div>
      </div>
    </div>
  );
}

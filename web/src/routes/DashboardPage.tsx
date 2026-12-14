import { keepPreviousData, useQuery } from '@tanstack/react-query';
import { BarChart3, Database, RefreshCw } from 'lucide-react';
import { fetchActivityStats, fetchStats } from '../api';
import { queryKeys } from '../api/queries';
import { AccountTable } from '../components/dashboard/AccountTable';
import { ChatRankings } from '../components/dashboard/ChatRankings';
import { MonthlyActivityChart, SourceDonutChart } from '../components/dashboard/DashboardCharts';
import { KpiCards } from '../components/dashboard/KpiCards';
import { PageHeader } from '../components/layout/PageHeader';
import { SpaLink } from '../components/ui/SpaLink';
import { ErrorState } from '../components/ui/States';
import { useI18n } from '../i18n';

export interface DashboardPageProps {
  account?: string;
  onSelectAccount?: (accountId: string | undefined) => void;
}

export function DashboardPage({ account, onSelectAccount }: DashboardPageProps) {
  const { t } = useI18n();
  // Intentionally omit TanStack Query's unmount `signal` so navigating to Chats/Messages/People
  // while Dashboard is loading lets `/v1/stats` finish in the background and populate the cache.
  const { data: stats, isLoading, isError, refetch } = useQuery({
    queryKey: queryKeys.stats(account),
    queryFn: () => fetchStats(account, { include_activity: true, activity_limit: 12 }),
    placeholderData: keepPreviousData,
    staleTime: 60_000,
    refetchInterval: (q) => (q.state.data?.ingestion?.active ? 5000 : false),
  });

  const activityQuery = useQuery({
    queryKey: queryKeys.statsActivity(account),
    queryFn: () => fetchActivityStats({ account, limit: 12 }),
    enabled: Boolean(stats) && stats?.monthly_activity === undefined,
    staleTime: 60_000,
  });

  const monthlyActivity = stats?.monthly_activity ?? activityQuery.data;

  if (isLoading) {
    return (
      <div className="ui-page" data-testid="dashboard-loading">
        <PageHeader
          icon={<BarChart3 className="h-4 w-4" />}
          title={t('dashboard.title')}
          subtitle={t('dashboard.computing')}
        />
        <div className="flex-1 min-h-0 overflow-y-auto custom-scroll p-4 sm:p-6">
          <div className="mx-auto max-w-5xl space-y-5">
            <div
              role="status"
              aria-live="polite"
              className="rounded-xl border border-blue-500/30 bg-blue-500/10 px-4 py-3 text-xs sm:text-sm text-slate-700 dark:text-slate-200 flex flex-wrap items-center justify-between gap-3"
            >
              <span>
                Computing vault statistics — this can take a few seconds on large vaults. Feel free to browse other pages while it loads:
              </span>
              <div className="flex items-center gap-2">
                <SpaLink href="/chats" className="ui-pill">Chats</SpaLink>
                <SpaLink href="/messages" className="ui-pill">Messages</SpaLink>
                <SpaLink href="/people" className="ui-pill">People</SpaLink>
              </div>
            </div>
            <div className="animate-pulse space-y-4">
              <div className="grid grid-cols-1 sm:grid-cols-3 gap-4">
                {[1, 2, 3].map((i) => (
                  <div key={i} className="h-28 rounded-xl bg-slate-200 dark:bg-slate-800" />
                ))}
              </div>
              <div className="h-56 rounded-xl bg-slate-200 dark:bg-slate-800" />
            </div>
          </div>
        </div>
      </div>
    );
  }

  if (isError || !stats) {
    return (
      <ErrorState
        testId="dashboard-error"
        message={t('dashboard.failed')}
        onRetry={() => void refetch()}
      />
    );
  }

  const ing = stats.ingestion;
  const pct =
    ing && ing.scanned_total > 0
      ? Math.min(100, Math.round((ing.processed / ing.scanned_total) * 100))
      : 0;

  return (
    <div data-testid="dashboard-view" className="ui-page">
      <PageHeader
        icon={<BarChart3 className="h-4 w-4" />}
        title={t('dashboard.title')}
        subtitle={`v${stats.version} · ${stats.commit} (${stats.build_time})`}
        actions={
          <button
            type="button"
            onClick={() => {
              void refetch();
              void activityQuery.refetch();
            }}
            data-testid="dashboard-refresh-btn"
            className="ui-btn-ghost min-h-[36px] text-xs"
          >
            <RefreshCw className="h-3.5 w-3.5" /> Refresh
          </button>
        }
      />
      <div className="flex-1 min-h-0 overflow-y-auto custom-scroll p-4 sm:p-6">
        <div className="mx-auto max-w-5xl space-y-6">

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
                  : t('dashboard.scanning')}
                {' · '}+{ing.newly_indexed.toLocaleString()} new
              </span>
            </div>
            <div className="h-2 w-full overflow-hidden rounded-full bg-slate-200 dark:bg-slate-800">
              <div className="h-full rounded-full bg-blue-600 transition-all duration-300" style={{ width: `${pct}%` }} />
            </div>
          </div>
        )}

        <KpiCards stats={stats} />

        {stats.embeddings?.enabled && (
          <div
            data-testid="embedding-stats-card"
            className="rounded-xl border border-indigo-200 dark:border-indigo-900/60 bg-indigo-50/70 dark:bg-indigo-950/30 p-4 shadow-sm"
          >
            <div className="flex flex-wrap items-center justify-between gap-2 text-xs font-medium text-indigo-800 dark:text-indigo-200">
              <span>
                Vector Embeddings ({stats.embeddings.provider} · {stats.embeddings.model} · {stats.embeddings.dimensions}d)
                {' · '}
                <SpaLink href="/embeddings" className="underline hover:text-indigo-600 dark:hover:text-indigo-100">
                  2D PCA Explorer
                </SpaLink>
              </span>
              <span className="tabular-nums font-semibold">
                {stats.embeddings.embedded_messages.toLocaleString()} / {stats.total_messages.toLocaleString()}
              </span>
            </div>
          </div>
        )}

        <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
          <SourceDonutChart sources={stats.sources} />
          {monthlyActivity && <MonthlyActivityChart data={monthlyActivity} />}
        </div>

        <AccountTable accounts={stats.accounts ?? []} onSelectAccount={onSelectAccount} />

        <ChatRankings stats={stats} />

        <div className="ui-card overflow-hidden">
          <div className="flex items-center gap-2 border-b border-slate-200 dark:border-slate-800 px-4 py-3">
            <Database className="h-4 w-4 text-blue-500" />
            <h2 className="text-sm font-semibold text-slate-900 dark:text-white">Messages by Source</h2>
          </div>
          <div className="sm:overflow-x-auto">
            <table className="w-full text-left text-sm">
              <thead className="bg-slate-50 dark:bg-slate-950/60 text-xs uppercase text-slate-500 dark:text-slate-400">
                <tr>
                  <th className="px-4 py-2.5">Source</th>
                  <th className="px-4 py-2.5">Messages</th>
                  <th className="px-4 py-2.5">Chats</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-100 dark:divide-slate-800">
                {stats.sources.map((s) => (
                  <tr key={s.source} className="hover:bg-slate-50 dark:hover:bg-slate-800/40">
                    <td className="px-4 py-2.5 font-medium capitalize text-slate-900 dark:text-slate-100">{s.source}</td>
                    <td className="px-4 py-2.5 tabular-nums text-slate-700 dark:text-slate-300">{s.message_count.toLocaleString()}</td>
                    <td className="px-4 py-2.5 tabular-nums text-slate-700 dark:text-slate-300">{s.chat_count.toLocaleString()}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
        </div>
      </div>
    </div>
  );
}

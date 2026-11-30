import type { VaultStats } from '../../api';
import { formatDate } from '../../lib/format';
import { SpaLink } from '../ui/SpaLink';

export function ChatRankings({ stats }: { stats: VaultStats }) {
  return (
    <div className="space-y-6">
      <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
        {stats.media_types && stats.media_types.length > 0 && (
          <div className="ui-card p-5">
            <h2 className="text-sm font-semibold text-slate-800 dark:text-slate-200 mb-3">
              Attachments by Media Type
            </h2>
            <div className="flex flex-wrap gap-2">
              {stats.media_types.map((mt) => (
                <SpaLink
                  key={mt.media_type}
                  href={`/search?media_type=${encodeURIComponent(mt.media_type)}`}
                  className="ui-pill hover:border-blue-500"
                >
                  <span className="capitalize">{mt.media_type}</span>
                  <span className="font-bold text-indigo-600 dark:text-indigo-400">
                    {mt.count.toLocaleString()}
                  </span>
                </SpaLink>
              ))}
            </div>
          </div>
        )}

        {stats.recent_chats && stats.recent_chats.length > 0 && (
          <div className="ui-card overflow-hidden">
            <div className="px-5 py-3.5 border-b border-slate-200 dark:border-slate-800">
              <h2 className="text-sm font-semibold text-slate-800 dark:text-slate-200">
                Most Recent Chats
              </h2>
            </div>
            <div className="divide-y divide-slate-100 dark:divide-slate-800/80">
              {stats.recent_chats.map((c) => (
                <SpaLink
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
                </SpaLink>
              ))}
            </div>
          </div>
        )}
      </div>

      {stats.top_chats && stats.top_chats.length > 0 && (
        <div className="ui-card overflow-hidden">
          <div className="px-5 py-3.5 border-b border-slate-200 dark:border-slate-800">
            <h2 className="text-sm font-semibold text-slate-800 dark:text-slate-200">
              Top 5 Largest Chats
            </h2>
          </div>
          <div className="divide-y divide-slate-100 dark:divide-slate-800/80">
            {stats.top_chats.map((c) => (
              <SpaLink
                key={c.id}
                href={`/chats/${encodeURIComponent(c.id)}`}
                className="flex items-center justify-between px-5 py-3 hover:bg-slate-50 dark:hover:bg-slate-800/50 transition-colors"
              >
                <div className="min-w-0 pr-4">
                  <div className="text-sm font-medium text-slate-900 dark:text-slate-100 truncate">
                    {c.name || c.id}
                  </div>
                  <div className="text-xs text-slate-500 dark:text-slate-400">{c.source}</div>
                </div>
                <div className="text-sm font-semibold text-indigo-600 dark:text-indigo-400 whitespace-nowrap">
                  {c.message_count.toLocaleString()} msgs
                </div>
              </SpaLink>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

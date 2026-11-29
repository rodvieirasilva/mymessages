import { useState } from 'react';
import type { MonthlyActivityPoint, SourceStats } from '../api';

const PALETTE = ['#6366f1', '#10b981', '#f59e0b', '#ec4899', '#06b6d4', '#8b5cf6'];

export function SourceDonutChart({ sources }: { sources: SourceStats[] }) {
  const [activeIdx, setActiveIdx] = useState<number | null>(null);
  const total = sources.reduce((sum, s) => sum + s.message_count, 0);
  if (total === 0) return null;

  const r = 42;
  const c = 2 * Math.PI * r;
  let offset = 0;

  return (
    <div className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 shadow-sm">
      <h2 className="text-sm font-semibold text-slate-800 dark:text-slate-200 mb-3">
        Messages by Source (Interactive)
      </h2>
      <div className="flex flex-col sm:flex-row items-center gap-6">
        <svg viewBox="0 0 120 120" className="w-32 h-32 shrink-0 -rotate-90">
          {sources.map((s, i) => {
            const frac = s.message_count / total;
            const dash = frac * c;
            const segOffset = offset;
            offset += dash;
            const isActive = activeIdx === i;
            return (
              <circle
                key={s.source}
                cx="60"
                cy="60"
                r={r}
                fill="none"
                stroke={PALETTE[i % PALETTE.length]}
                strokeWidth={isActive ? 18 : 14}
                strokeDasharray={`${dash} ${c - dash}`}
                strokeDashoffset={-segOffset}
                className="cursor-pointer transition-all"
                onMouseEnter={() => setActiveIdx(i)}
                onMouseLeave={() => setActiveIdx(null)}
                onClick={() => {
                  window.location.href = `/?source=${encodeURIComponent(s.source)}`;
                }}
              />
            );
          })}
        </svg>
        <div className="flex-1 w-full space-y-1.5">
          {sources.map((s, i) => {
            const pct = ((s.message_count / total) * 100).toFixed(1);
            return (
              <a
                key={s.source}
                href={`/?source=${encodeURIComponent(s.source)}`}
                onMouseEnter={() => setActiveIdx(i)}
                onMouseLeave={() => setActiveIdx(null)}
                className={`flex items-center justify-between rounded-lg px-2.5 py-1 text-xs transition-colors ${
                  activeIdx === i ? 'bg-slate-100 dark:bg-slate-800' : 'hover:bg-slate-50 dark:hover:bg-slate-800/50'
                }`}
              >
                <span className="flex items-center gap-2 font-medium text-slate-800 dark:text-slate-200 capitalize">
                  <span
                    className="h-2.5 w-2.5 rounded-full"
                    style={{ backgroundColor: PALETTE[i % PALETTE.length] }}
                  />
                  {s.source}
                </span>
                <span className="tabular-nums text-slate-600 dark:text-slate-400">
                  {s.message_count.toLocaleString()} ({pct}%)
                </span>
              </a>
            );
          })}
        </div>
      </div>
    </div>
  );
}

export function MonthlyActivityChart({ data }: { data: MonthlyActivityPoint[] }) {
  const [hovered, setHovered] = useState<MonthlyActivityPoint | null>(null);
  if (data.length === 0) return null;

  const maxTotal = Math.max(...data.map((d) => d.total), 1);

  return (
    <div className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 shadow-sm">
      <div className="flex items-center justify-between mb-3">
        <h2 className="text-sm font-semibold text-slate-800 dark:text-slate-200">
          Monthly Activity (Sent vs Received)
        </h2>
        <div className="text-xs text-slate-500 dark:text-slate-400 h-4">
          {hovered ? (
            <span>
              <strong className="text-slate-800 dark:text-slate-200">{hovered.month}</strong>:{' '}
              <span className="text-indigo-500">{hovered.sent.toLocaleString()} sent</span> ·{' '}
              <span className="text-emerald-500">{hovered.received.toLocaleString()} received</span>
            </span>
          ) : (
            <span>Hover a bar for details</span>
          )}
        </div>
      </div>
      <div className="flex items-end gap-1.5 h-36 pt-2">
        {data.map((d) => {
          const sentH = Math.round((d.sent / maxTotal) * 100);
          const recvH = Math.round((d.received / maxTotal) * 100);
          return (
            <div
              key={d.month}
              className="flex-1 flex flex-col items-center h-full justify-end group cursor-pointer"
              onMouseEnter={() => setHovered(d)}
              onMouseLeave={() => setHovered(null)}
            >
              <div className="w-full max-w-[28px] flex flex-col justify-end h-full">
                <div
                  className="w-full bg-indigo-500/85 group-hover:bg-indigo-400 rounded-t-sm transition-all"
                  style={{ height: `${sentH}%` }}
                />
                <div
                  className="w-full bg-emerald-500/85 group-hover:bg-emerald-400 rounded-b-sm transition-all"
                  style={{ height: `${recvH}%` }}
                />
              </div>
              <span className="mt-1 text-[10px] text-slate-400 truncate max-w-full">
                {d.month.slice(2)}
              </span>
            </div>
          );
        })}
      </div>
    </div>
  );
}

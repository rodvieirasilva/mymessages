import { useState } from 'react';
import type { MonthlyActivityPoint, SourceStats } from '../../api';
import { SpaLink } from '../ui/SpaLink';

const PALETTE = ['#6366f1', '#10b981', '#f59e0b', '#ec4899', '#06b6d4', '#8b5cf6'];

export function SourceDonutChart({ sources }: { sources: SourceStats[] }) {
  const [activeIdx, setActiveIdx] = useState<number | null>(null);
  const total = sources.reduce((sum, s) => sum + s.message_count, 0);
  if (total === 0) return null;

  const r = 42;
  const c = 2 * Math.PI * r;
  let offset = 0;

  return (
    <div className="ui-card p-5" data-testid="source-donut-chart">
      <h2 className="text-sm font-semibold text-slate-800 dark:text-slate-200 mb-3">
        Messages by Source (Interactive)
      </h2>
      <div className="flex flex-col sm:flex-row items-center gap-6">
        <svg viewBox="0 0 120 120" className="w-32 h-32 shrink-0 -rotate-90" aria-label="Source distribution">
          {sources.map((s, i) => {
            const frac = s.message_count / total;
            const dash = frac * c;
            const segOffset = offset;
            offset += dash;
            const isActive = activeIdx === i;
            return (
              // biome-ignore lint/a11y/useSemanticElements: SVG circle cannot be an HTML button
              <circle
                key={s.source}
                role="button"
                tabIndex={0}
                aria-label={`${s.source}: ${s.message_count.toLocaleString()}`}
                cx="60"
                cy="60"
                r={r}
                fill="none"
                stroke={PALETTE[i % PALETTE.length]}
                strokeWidth={isActive ? 18 : 14}
                strokeDasharray={`${dash} ${c - dash}`}
                strokeDashoffset={-segOffset}
                className="cursor-pointer transition-all focus:outline-none"
                onMouseEnter={() => setActiveIdx(i)}
                onMouseLeave={() => setActiveIdx(null)}
                onClick={() => setActiveIdx(isActive ? null : i)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' || e.key === ' ') {
                    e.preventDefault();
                    setActiveIdx(isActive ? null : i);
                  }
                }}
              />
            );
          })}
        </svg>
        <div className="flex-1 w-full space-y-1.5">
          {sources.map((s, i) => {
            const pct = ((s.message_count / total) * 100).toFixed(1);
            return (
              <SpaLink
                key={s.source}
                href={`/search?source=${encodeURIComponent(s.source)}`}
                onMouseEnter={() => setActiveIdx(i)}
                onMouseLeave={() => setActiveIdx(null)}
                className={`flex items-center justify-between rounded-lg px-2.5 py-1.5 text-xs transition-colors ${
                  activeIdx === i
                    ? 'bg-slate-100 dark:bg-slate-800'
                    : 'hover:bg-slate-50 dark:hover:bg-slate-800/50'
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
              </SpaLink>
            );
          })}
        </div>
      </div>
    </div>
  );
}

export function MonthlyActivityChart({ data }: { data: MonthlyActivityPoint[] }) {
  const [selected, setSelected] = useState<MonthlyActivityPoint | null>(null);
  if (data.length === 0) return null;

  const maxTotal = Math.max(...data.map((d) => d.total), 1);

  return (
    <div className="ui-card p-5" data-testid="monthly-activity-chart">
      <div className="flex flex-wrap items-center justify-between gap-2 mb-3">
        <h2 className="text-sm font-semibold text-slate-800 dark:text-slate-200">
          Monthly Activity (Sent vs Received)
        </h2>
        <div className="text-xs text-slate-500 dark:text-slate-400 min-h-[16px]">
          {selected ? (
            <span>
              <strong className="text-slate-800 dark:text-slate-200">{selected.month}</strong>:{' '}
              <span className="text-indigo-500">{selected.sent.toLocaleString()} sent</span> ·{' '}
              <span className="text-emerald-500">{selected.received.toLocaleString()} received</span>
            </span>
          ) : (
            <span>Hover or tap a bar</span>
          )}
        </div>
      </div>
      <div className="flex items-end gap-1.5 h-36 pt-2">
        {data.map((d) => {
          const sentH = Math.round((d.sent / maxTotal) * 100);
          const recvH = Math.round((d.received / maxTotal) * 100);
          return (
            <button
              key={d.month}
              type="button"
              onMouseEnter={() => setSelected(d)}
              onMouseLeave={() => setSelected(null)}
              onClick={() => setSelected(d)}
              className="flex-1 flex flex-col items-center h-full justify-end group cursor-pointer focus-visible:outline-none"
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
            </button>
          );
        })}
      </div>
    </div>
  );
}

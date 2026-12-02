import { useState } from 'react';
import { SpaLink } from '../ui/SpaLink';

export const CHART_PALETTE = [
  '#2563eb',
  '#10b981',
  '#f59e0b',
  '#ec4899',
  '#06b6d4',
  '#8b5cf6',
  '#ef4444',
  '#14b8a6',
  '#64748b',
];

export interface DonutSlice {
  id: string;
  label: string;
  value: number;
  href?: string;
}

export interface DonutChartProps {
  title?: string;
  slices: DonutSlice[];
  testId?: string;
  centerLabel?: string;
}

export function DonutChart({ title, slices, testId, centerLabel }: DonutChartProps) {
  const [activeIdx, setActiveIdx] = useState<number | null>(null);
  const nonZero = slices.filter((s) => s.value > 0);
  const total = nonZero.reduce((sum, s) => sum + s.value, 0);
  if (total === 0) return null;

  const r = 42;
  const c = 2 * Math.PI * r;
  let offset = 0;

  return (
    <div data-testid={testId} className="space-y-3">
      {title && (
        <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
          {title}
        </h3>
      )}
      <div className="flex flex-col sm:flex-row items-center gap-4">
        <div className="relative w-32 h-32 shrink-0">
          <svg
            viewBox="0 0 120 120"
            className="w-full h-full -rotate-90"
            role="img"
            aria-label={title || 'Distribution chart'}
          >
            {nonZero.map((s, i) => {
              const frac = s.value / total;
              const dash = frac * c;
              const segOffset = offset;
              offset += dash;
              const isActive = activeIdx === i;
              return (
                // biome-ignore lint/a11y/useSemanticElements: SVG circle cannot be an HTML button
                <circle
                  key={s.id}
                  role="button"
                  tabIndex={0}
                  aria-label={`${s.label}: ${s.value.toLocaleString()}`}
                  cx="60"
                  cy="60"
                  r={r}
                  fill="none"
                  stroke={CHART_PALETTE[i % CHART_PALETTE.length]}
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
          <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center text-center px-2">
            <span className="text-sm font-bold text-slate-900 dark:text-white tabular-nums">
              {activeIdx !== null ? nonZero[activeIdx].value.toLocaleString() : total.toLocaleString()}
            </span>
            <span className="text-[10px] text-slate-500 dark:text-slate-400 truncate max-w-[72px]">
              {activeIdx !== null ? nonZero[activeIdx].label : (centerLabel ?? 'total')}
            </span>
          </div>
        </div>

        <div className="flex-1 w-full space-y-1">
          {nonZero.map((s, i) => {
            const pct = ((s.value / total) * 100).toFixed(1);
            const rowClass = `flex items-center justify-between gap-2 rounded-md px-2 py-1 text-xs transition-colors ${
              activeIdx === i
                ? 'bg-slate-100 dark:bg-slate-800'
                : 'hover:bg-slate-50 dark:hover:bg-slate-800/50'
            }`;
            const content = (
              <>
                <span className="flex items-center gap-2 min-w-0">
                  <span
                    className="w-2.5 h-2.5 rounded-full shrink-0"
                    style={{ backgroundColor: CHART_PALETTE[i % CHART_PALETTE.length] }}
                  />
                  <span className="truncate text-slate-700 dark:text-slate-200">{s.label}</span>
                </span>
                <span className="font-mono text-[11px] text-slate-500 dark:text-slate-400 shrink-0 tabular-nums">
                  {s.value.toLocaleString()} ({pct}%)
                </span>
              </>
            );
            return s.href ? (
              <SpaLink
                key={s.id}
                href={s.href}
                onMouseEnter={() => setActiveIdx(i)}
                onMouseLeave={() => setActiveIdx(null)}
                className={rowClass}
              >
                {content}
              </SpaLink>
            ) : (
              <button
                type="button"
                key={s.id}
                onMouseEnter={() => setActiveIdx(i)}
                onMouseLeave={() => setActiveIdx(null)}
                onClick={() => setActiveIdx(activeIdx === i ? null : i)}
                className={`${rowClass} w-full text-left`}
              >
                {content}
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}

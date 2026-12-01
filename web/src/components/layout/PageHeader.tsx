import type { ReactNode } from 'react';

export interface PageHeaderProps {
  icon: ReactNode;
  title: string;
  subtitle?: string;
  badge?: string | number | null;
  actions?: ReactNode;
  testId?: string;
}

export function PageHeader({
  icon,
  title,
  subtitle,
  badge,
  actions,
  testId,
}: PageHeaderProps) {
  return (
    <div
      data-testid={testId ?? 'page-header'}
      className="shrink-0 border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 px-4 py-2.5 flex flex-wrap items-center justify-between gap-2"
    >
      <div className="flex items-center gap-2.5 min-w-0">
        <span
          aria-hidden="true"
          className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-blue-500/10 text-blue-600 dark:text-blue-400"
        >
          {icon}
        </span>
        <div className="min-w-0">
          <div className="flex items-center gap-2">
            <h1 className="text-base sm:text-lg font-bold tracking-tight text-slate-900 dark:text-white truncate">
              {title}
            </h1>
            {badge !== undefined && badge !== null && badge !== '' && (
              <span
                aria-live="polite"
                className="inline-flex items-center rounded-full bg-slate-100 dark:bg-slate-800 px-2 py-0.5 text-[11px] font-semibold text-slate-600 dark:text-slate-300"
              >
                {badge}
              </span>
            )}
          </div>
          {subtitle && (
            <p className="text-xs text-slate-500 dark:text-slate-400 truncate">
              {subtitle}
            </p>
          )}
        </div>
      </div>
      {actions && <div className="flex items-center gap-2 shrink-0">{actions}</div>}
    </div>
  );
}

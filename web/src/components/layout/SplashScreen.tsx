import { AlertTriangle, Loader2, RefreshCw } from 'lucide-react';
import type { HealthStatus } from '../../types';
import { BrandMark } from '../ui/BrandMark';
import { useI18n } from '../../i18n';

interface SplashScreenProps {
  health?: HealthStatus;
  error?: string | null;
  onRetry?: () => void;
}

export function SplashScreen({ health, error, onRetry }: SplashScreenProps) {
  const { t } = useI18n();
  const secs = health?.elapsed_ms ? Math.floor(health.elapsed_ms / 1000) : 0;
  const phase = health?.phase?.replace(/_/g, ' ') || 'starting server';

  return (
    <div
      data-testid="boot-splash"
      role={error ? 'alert' : 'status'}
      aria-live="polite"
      className="h-dvh w-full flex flex-col items-center justify-center bg-slate-50 dark:bg-slate-950 text-slate-900 dark:text-slate-100 px-6 text-center"
    >
      <div className="flex flex-col items-center gap-4 max-w-sm w-full">
        <BrandMark className="h-16 w-16 shadow-lg rounded-2xl" />
        <h1 className="text-2xl font-bold tracking-tight">mymessages</h1>
        {error ? (
          <div data-testid="boot-splash-error" className="flex flex-col items-center gap-3 w-full">
            <div className="flex items-center gap-2 text-sm font-medium text-red-700 dark:text-red-400">
              <AlertTriangle className="h-4 w-4 shrink-0" />
              <span>{t('splash.unreachable')}</span>
            </div>
            <p className="text-xs text-slate-600 dark:text-slate-400">{error}</p>
            {onRetry && (
              <button
                type="button"
                data-testid="boot-splash-retry"
                onClick={onRetry}
                className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-lg text-xs font-medium bg-blue-600 hover:bg-blue-700 text-white transition-colors"
              >
                <RefreshCw className="h-3.5 w-3.5" />
                Retry connection
              </button>
            )}
          </div>
        ) : (
          <>
            <div className="flex items-center gap-2.5 text-sm text-slate-600 dark:text-slate-300">
              <Loader2 className="h-4 w-4 animate-spin text-blue-600 dark:text-blue-400 shrink-0" />
              <span data-testid="boot-splash-phase" className="capitalize">
                {health?.message || t('splash.initializing', { phase })}
              </span>
            </div>
            <div
              data-testid="boot-splash-progress"
              className="relative w-full h-1.5 rounded-full bg-slate-200 dark:bg-slate-800 overflow-hidden"
            >
              <div className="absolute inset-y-0 w-2/5 rounded-full bg-gradient-to-r from-blue-500 via-indigo-500 to-blue-500 animate-indeterminate" />
            </div>
            {secs > 0 && (
              <span data-testid="boot-splash-elapsed" className="text-xs text-slate-500 dark:text-slate-400 tabular-nums">
                Elapsed: {secs}s
              </span>
            )}
          </>
        )}
      </div>
    </div>
  );
}

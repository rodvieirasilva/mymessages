import { Loader2 } from 'lucide-react';
import type { HealthStatus } from '../../types';
import { BrandMark } from '../ui/BrandMark';

export function SplashScreen({ health }: { health?: HealthStatus }) {
  const secs = health?.elapsed_ms ? Math.floor(health.elapsed_ms / 1000) : 0;
  const phase = health?.phase?.replace(/_/g, ' ') || 'starting server';

  return (
    <div
      data-testid="boot-splash"
      role="status"
      aria-live="polite"
      className="h-dvh w-full flex flex-col items-center justify-center bg-slate-50 dark:bg-slate-950 text-slate-900 dark:text-slate-100 px-6 text-center"
    >
      <div className="flex flex-col items-center gap-4 max-w-sm w-full">
        <BrandMark className="h-16 w-16 shadow-lg rounded-2xl" />
        <h1 className="text-2xl font-bold tracking-tight">mymessages</h1>
        <div className="flex items-center gap-2.5 text-sm text-slate-600 dark:text-slate-300">
          <Loader2 className="h-4 w-4 animate-spin text-blue-600 dark:text-blue-400 shrink-0" />
          <span data-testid="boot-splash-phase" className="capitalize">
            {health?.message || `Initializing (${phase})...`}
          </span>
        </div>
        <div className="w-full h-1.5 rounded-full bg-slate-200 dark:bg-slate-800 overflow-hidden">
          <div className="h-full w-1/2 bg-blue-600 dark:bg-blue-500 rounded-full animate-pulse" />
        </div>
        <span data-testid="boot-splash-elapsed" className="text-xs text-slate-500 dark:text-slate-400 tabular-nums">
          Elapsed: {secs}s
        </span>
      </div>
    </div>
  );
}

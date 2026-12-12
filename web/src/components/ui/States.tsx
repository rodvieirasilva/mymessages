import { Loader2, RefreshCw } from 'lucide-react';
import type { ReactNode } from 'react';
import { useI18n } from '../../i18n';

export function LoadingSpinner({
  label,
  testId,
}: {
  label?: string;
  testId?: string;
}) {
  const { t } = useI18n();
  return (
    <div
      data-testid={testId}
      role="status"
      aria-live="polite"
      className="flex-1 flex items-center justify-center p-6 text-sm font-medium text-slate-700 dark:text-slate-300"
    >
      <Loader2 className="h-5 w-5 animate-spin mr-2 text-blue-600 dark:text-blue-400" aria-hidden="true" />
      <span>{label ?? t('states.loading')}</span>
    </div>
  );
}

export function EmptyState({
  icon,
  title,
  subtitle,
  testId,
}: {
  icon?: ReactNode;
  title: string;
  subtitle?: string;
  testId?: string;
}) {
  return (
    <div
      data-testid={testId}
      className="flex-1 flex flex-col items-center justify-center p-6 text-center text-slate-500 dark:text-slate-400"
    >
      {icon && <div className="mb-3 opacity-40">{icon}</div>}
      <p className="text-sm font-medium text-slate-700 dark:text-slate-300">{title}</p>
      {subtitle && <p className="mt-1 text-xs max-w-md">{subtitle}</p>}
    </div>
  );
}

export function ErrorState({
  message,
  onRetry,
  testId,
}: {
  message: string;
  onRetry?: () => void;
  testId?: string;
}) {
  const { t } = useI18n();
  return (
    <div
      data-testid={testId}
      role="alert"
      className="flex-1 flex flex-col items-center justify-center gap-3 p-6 text-center"
    >
      <p className="text-sm font-medium text-red-600 dark:text-red-400">{message}</p>
      {onRetry && (
        <button type="button" onClick={onRetry} className="ui-btn-primary">
          <RefreshCw className="h-3.5 w-3.5" /> {t('states.retry')}
        </button>
      )}
    </div>
  );
}

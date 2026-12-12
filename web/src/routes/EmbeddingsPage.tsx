import { useMemo, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import { Sparkles } from 'lucide-react';
import { fetchEmbeddingsProjection, type EmbeddingPoint } from '../api';
import { PageHeader } from '../components/layout/PageHeader';
import { EmptyState, ErrorState, LoadingSpinner } from '../components/ui/States';
import { formatDate } from '../lib/format';
import { useI18n } from '../i18n';

const SOURCE_COLORS: Record<string, string> = {
  whatsapp: '#22c55e',
  telegram: '#38bdf8',
  sms: '#f59e0b',
};

export interface EmbeddingsPageProps {
  account?: string;
}

export function EmbeddingsPage({ account }: EmbeddingsPageProps) {
  const { t } = useI18n();
  const navigate = useNavigate();
  const [sourceFilter, setSourceFilter] = useState<string>('');
  const [limit, setLimit] = useState<number>(500);
  const [hovered, setHovered] = useState<EmbeddingPoint | null>(null);

  const { data: points = [], isLoading, error, refetch } = useQuery({
    queryKey: ['embeddings-projection', sourceFilter, limit, account ?? null],
    queryFn: ({ signal }) => fetchEmbeddingsProjection(sourceFilter || undefined, limit, account, signal),
  });

  const bounds = useMemo(() => {
    if (points.length === 0) return { minX: -1, maxX: 1, minY: -1, maxY: 1 };
    let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
    for (const p of points) {
      if (p.x < minX) minX = p.x;
      if (p.x > maxX) maxX = p.x;
      if (p.y < minY) minY = p.y;
      if (p.y > maxY) maxY = p.y;
    }
    const padX = (maxX - minX || 1) * 0.08;
    const padY = (maxY - minY || 1) * 0.08;
    return { minX: minX - padX, maxX: maxX + padX, minY: minY - padY, maxY: maxY + padY };
  }, [points]);

  const toSvgX = (x: number) => ((x - bounds.minX) / (bounds.maxX - bounds.minX || 1)) * 760 + 20;
  const toSvgY = (y: number) => 460 - ((y - bounds.minY) / (bounds.maxY - bounds.minY || 1)) * 420;

  return (
    <div data-testid="embeddings-page" className="ui-page">
      <PageHeader
        icon={<Sparkles className="h-4 w-4" />}
        title={t('embeddings.title')}
        subtitle="2D PCA semantic cluster explorer"
        badge={points.length > 0 ? `${points.length.toLocaleString()} pts` : null}
        actions={
          <div className="flex items-center gap-2 text-xs">
            <select
              aria-label={t('embeddings.filterSource')}
              value={sourceFilter}
              onChange={(e) => setSourceFilter(e.target.value)}
              className="ui-input w-auto min-h-[36px] text-xs"
            >
              <option value="">{t('embeddings.allSources')}</option>
              <option value="whatsapp">{t('facets.source.whatsapp')}</option>
              <option value="telegram">{t('facets.source.telegram')}</option>
              <option value="sms">{t('facets.source.sms')}</option>
            </select>
            <select
              aria-label={t('embeddings.sampleSize')}
              value={limit}
              onChange={(e) => setLimit(Number(e.target.value))}
              className="ui-input w-auto min-h-[36px] text-xs"
            >
              <option value={250}>250 points</option>
              <option value={500}>500 points</option>
              <option value={1000}>1,000 points</option>
              <option value={2000}>2,000 points</option>
            </select>
          </div>
        }
      />
      <div className="flex-1 min-h-0 overflow-y-auto custom-scroll p-4 sm:p-6">
        <div className="mx-auto w-full max-w-6xl space-y-4">
        <div className="relative rounded-xl border border-slate-200 bg-white p-4 shadow-sm dark:border-slate-800 dark:bg-slate-900">
          {isLoading ? (
            <LoadingSpinner label={t('embeddings.computing')} />
          ) : error ? (
            <ErrorState
              testId="embeddings-error-state"
              message={error instanceof Error ? error.message : String(error)}
              onRetry={() => void refetch()}
            />
          ) : points.length === 0 ? (
            <EmptyState
              icon={<Sparkles className="h-10 w-10" />}
              title={t('embeddings.empty.title')}
              subtitle={t('embeddings.empty.subtitle')}
            />
          ) : (
            <svg
              role="img"
              aria-label={`2D PCA scatter plot of ${points.length} message embeddings`}
              viewBox="0 0 800 480"
              className="h-[460px] w-full rounded-lg bg-slate-50 dark:bg-slate-950/60"
            >
              {points.map((pt) => (
                <a
                  key={pt.id}
                  href={`/chats/${encodeURIComponent(pt.conversation_id)}`}
                  aria-label={t('embeddings.openConversation', { id: pt.conversation_id })}
                  onMouseEnter={() => setHovered(pt)}
                  onMouseLeave={() => setHovered(null)}
                  onFocus={() => setHovered(pt)}
                  onBlur={() => setHovered(null)}
                  onClick={(e) => {
                    if (!e.metaKey && !e.ctrlKey && !e.shiftKey && !e.altKey) {
                      e.preventDefault();
                      navigate({ to: '/chats/$chatId', params: { chatId: pt.conversation_id } });
                    }
                  }}
                >
                  <circle
                    cx={toSvgX(pt.x)}
                    cy={toSvgY(pt.y)}
                    r={hovered?.id === pt.id ? 6 : 3.5}
                    fill={SOURCE_COLORS[pt.source] ?? '#818cf8'}
                    fillOpacity={hovered?.id === pt.id ? 1 : 0.72}
                    className="cursor-pointer transition-all"
                  />
                </a>
              ))}
            </svg>
          )}

          {hovered && (
            <div className="mt-3 rounded-lg border border-slate-200 bg-slate-50 p-3 text-xs dark:border-slate-800 dark:bg-slate-950">
              <div className="flex items-center justify-between font-semibold">
                <span>
                  {hovered.conversation_name ?? hovered.conversation_id} · {hovered.sender_name ?? t('common.unknown')}
                </span>
                <span className="text-slate-400">{formatDate(hovered.timestamp)}</span>
              </div>
              <p className="mt-1 text-slate-600 dark:text-slate-300">{hovered.body_preview || '(no text)'}</p>
            </div>
          )}
        </div>
        </div>
      </div>
    </div>
  );
}

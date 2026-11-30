import { useMemo, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import { Sparkles, ArrowLeft } from 'lucide-react';
import { fetchEmbeddingsProjection, type EmbeddingPoint } from '../api';
import { SpaLink } from '../components/ui/SpaLink';
import { formatDate } from '../lib/format';

const SOURCE_COLORS: Record<string, string> = {
  whatsapp: '#22c55e',
  telegram: '#38bdf8',
  sms: '#f59e0b',
};

export function EmbeddingsPage() {
  const navigate = useNavigate();
  const [sourceFilter, setSourceFilter] = useState<string>('');
  const [limit, setLimit] = useState<number>(500);
  const [hovered, setHovered] = useState<EmbeddingPoint | null>(null);

  const { data: points = [], isLoading, error } = useQuery({
    queryKey: ['embeddings-projection', sourceFilter, limit],
    queryFn: () => fetchEmbeddingsProjection(sourceFilter || undefined, limit),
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
    <div className="flex min-h-screen flex-col bg-slate-50 text-slate-900 dark:bg-slate-950 dark:text-slate-100">
      <header className="border-b border-slate-200 bg-white px-4 py-3 dark:border-slate-800 dark:bg-slate-900">
        <div className="mx-auto flex max-w-6xl items-center justify-between">
          <SpaLink href="/dashboard" className="inline-flex items-center gap-1.5 text-sm font-medium text-slate-600 hover:text-slate-900 dark:text-slate-300 dark:hover:text-white">
            <ArrowLeft className="h-4 w-4" /> Dashboard
          </SpaLink>
          <span className="text-xs text-slate-400">2D PCA Embedding Explorer</span>
        </div>
      </header>
      <main className="mx-auto w-full max-w-6xl flex-1 space-y-4 p-4 sm:p-6">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2">
            <Sparkles className="h-5 w-5 text-indigo-500" />
            <h1 className="text-lg font-bold">Embeddings 2D PCA Explorer</h1>
          </div>
          <div className="flex items-center gap-2 text-xs">
            <select
              aria-label="Filter source"
              value={sourceFilter}
              onChange={(e) => setSourceFilter(e.target.value)}
              className="rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 dark:border-slate-700 dark:bg-slate-900"
            >
              <option value="">All sources</option>
              <option value="whatsapp">WhatsApp</option>
              <option value="telegram">Telegram</option>
              <option value="sms">SMS</option>
            </select>
            <select
              aria-label="Sample size"
              value={limit}
              onChange={(e) => setLimit(Number(e.target.value))}
              className="rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 dark:border-slate-700 dark:bg-slate-900"
            >
              <option value={250}>250 points</option>
              <option value={500}>500 points</option>
              <option value={1000}>1,000 points</option>
              <option value={2000}>2,000 points</option>
            </select>
          </div>
        </div>

        <div className="relative rounded-xl border border-slate-200 bg-white p-4 shadow-sm dark:border-slate-800 dark:bg-slate-900">
          {isLoading ? (
            <div className="py-24 text-center text-sm text-slate-500">Computing 2D PCA projection...</div>
          ) : error ? (
            <div className="py-24 text-center text-sm text-rose-500">{String(error)}</div>
          ) : points.length === 0 ? (
            <div className="py-24 text-center text-sm text-slate-500">No embeddings indexed yet.</div>
          ) : (
            <svg viewBox="0 0 800 480" className="h-[460px] w-full rounded-lg bg-slate-50 dark:bg-slate-950/60">
              {points.map((pt) => (
                <circle
                  key={pt.id}
                  cx={toSvgX(pt.x)}
                  cy={toSvgY(pt.y)}
                  r={hovered?.id === pt.id ? 6 : 3.5}
                  fill={SOURCE_COLORS[pt.source] ?? '#818cf8'}
                  fillOpacity={hovered?.id === pt.id ? 1 : 0.72}
                  className="cursor-pointer transition-all"
                  onMouseEnter={() => setHovered(pt)}
                  onMouseLeave={() => setHovered(null)}
                  onClick={() => navigate({ to: '/chats/$chatId', params: { chatId: pt.conversation_id } })}
                />
              ))}
            </svg>
          )}

          {hovered && (
            <div className="mt-3 rounded-lg border border-slate-200 bg-slate-50 p-3 text-xs dark:border-slate-800 dark:bg-slate-950">
              <div className="flex items-center justify-between font-semibold">
                <span>
                  {hovered.conversation_name ?? hovered.conversation_id} · {hovered.sender_name ?? 'Unknown'}
                </span>
                <span className="text-slate-400">{formatDate(hovered.timestamp)}</span>
              </div>
              <p className="mt-1 text-slate-600 dark:text-slate-300">{hovered.body_preview || '(no text)'}</p>
            </div>
          )}
        </div>
      </main>
    </div>
  );
}

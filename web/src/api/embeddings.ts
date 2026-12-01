import { fetchJson } from './client';

export interface EmbeddingPoint {
  id: string;
  x: number;
  y: number;
  source: string;
  account: string;
  conversation_id: string;
  conversation_name: string | null;
  sender_name: string | null;
  timestamp: number;
  is_from_me: boolean;
  body_preview: string;
}

export async function fetchEmbeddingsProjection(
  source?: string,
  limit = 500,
  account?: string,
  signal?: AbortSignal,
): Promise<EmbeddingPoint[]> {
  const qs = new URLSearchParams({ limit: String(limit) });
  if (source) qs.set('source', source);
  if (account) qs.set('account', account);
  return fetchJson<EmbeddingPoint[]>(
    `/embeddings/projection?${qs.toString()}`,
    { signal },
    'Failed to load embeddings',
  );
}

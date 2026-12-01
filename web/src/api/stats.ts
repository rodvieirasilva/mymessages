import { fetchJson } from './client';

export interface SourceStats {
  source: string;
  message_count: number;
  chat_count: number;
}

export interface IngestionStatus {
  active: boolean;
  phase: string;
  scanned_total: number;
  processed: number;
  newly_indexed: number;
  last_completed_at: number | null;
}

export interface VaultStats {
  version: string;
  build_time: string;
  commit: string;
  db_path: string;
  db_size_bytes: number;
  total_messages: number;
  sent_messages?: number;
  received_messages?: number;
  messages_with_media?: number;
  total_chats: number;
  group_chats?: number;
  direct_chats?: number;
  total_attachments?: number;
  oldest_timestamp?: number | null;
  newest_timestamp?: number | null;
  top_chats?: Array<{
    id: string;
    name: string | null;
    source: string;
    message_count: number;
  }>;
  recent_chats?: Array<{
    id: string;
    name: string | null;
    source: string;
    last_message_at: number;
    message_count: number;
  }>;
  media_types?: Array<{
    media_type: string;
    count: number;
  }>;
  accounts?: Array<{
    account: string;
    account_alias?: string | null;
    source: string;
    chat_count: number;
    sent_count: number;
    received_count: number;
    total_count: number;
  }>;
  sources: SourceStats[];
  ingestion?: IngestionStatus;
  monthly_activity?: MonthlyActivityPoint[];
  embeddings?: {
    enabled: boolean;
    provider: string;
    model: string;
    dimensions: number;
    embedded_messages: number;
  };
}

export interface MonthlyActivityPoint {
  month: string;
  sent: number;
  received: number;
  total: number;
}

export async function fetchStats(
  account?: string,
  options?: { include_activity?: boolean; activity_limit?: number; signal?: AbortSignal },
): Promise<VaultStats> {
  const qs = new URLSearchParams();
  if (account) qs.set('account', account);
  if (options?.include_activity) qs.set('include_activity', 'true');
  if (options?.activity_limit !== undefined) qs.set('activity_limit', String(options.activity_limit));
  const suffix = qs.toString() ? `?${qs.toString()}` : '';
  return fetchJson<VaultStats>(`/stats${suffix}`, { signal: options?.signal }, 'Failed to fetch stats');
}

export async function fetchActivityStats(params?: {
  account?: string;
  source?: string;
  limit?: number;
  signal?: AbortSignal;
}): Promise<MonthlyActivityPoint[]> {
  const qs = new URLSearchParams();
  if (params?.account) qs.set('account', params.account);
  if (params?.source) qs.set('source', params.source);
  if (params?.limit) qs.set('limit', String(params.limit));
  const suffix = qs.toString() ? `?${qs.toString()}` : '';
  return fetchJson<MonthlyActivityPoint[]>(
    `/stats/activity${suffix}`,
    { signal: params?.signal },
    'Failed to fetch activity stats',
  );
}

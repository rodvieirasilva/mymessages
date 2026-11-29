import type { AccountSummary, ChatSummary, SearchFilters, SearchResult } from './types';

const BASE_URL = '/v1';

export function getAttachmentUrl(id: string): string {
  return `${BASE_URL}/attachments/${encodeURIComponent(id)}`;
}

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
    source: string;
    chat_count: number;
    sent_count: number;
    received_count: number;
    total_count: number;
  }>;
  sources: SourceStats[];
  ingestion?: IngestionStatus;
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

export async function fetchActivityStats(params?: {
  account?: string;
  source?: string;
  limit?: number;
}): Promise<MonthlyActivityPoint[]> {
  const qs = new URLSearchParams();
  if (params?.account) qs.set('account', params.account);
  if (params?.source) qs.set('source', params.source);
  if (params?.limit) qs.set('limit', String(params.limit));
  const suffix = qs.toString() ? `?${qs.toString()}` : '';
  const res = await fetch(`${BASE_URL}/stats/activity${suffix}`);
  if (!res.ok) {
    throw new Error(`Failed to fetch activity stats with status ${res.status}`);
  }
  return res.json();
}

export async function fetchStats(): Promise<VaultStats> {
  const res = await fetch(`${BASE_URL}/stats`);
  if (!res.ok) {
    throw new Error(`Failed to fetch stats with status ${res.status}`);
  }
  return res.json();
}

export async function fetchAccounts(): Promise<AccountSummary[]> {
  const res = await fetch(`${BASE_URL}/accounts`);
  if (!res.ok) {
    throw new Error(`Failed to fetch accounts with status ${res.status}`);
  }
  return res.json();
}

export async function searchMessages(filters: SearchFilters, signal?: AbortSignal): Promise<SearchResult[]> {
  const params = new URLSearchParams();
  if (filters.query) params.set('query', filters.query);
  if (filters.source) params.set('source', filters.source);
  if (filters.account) params.set('account', filters.account);
  if (filters.chat_id) params.set('chat_id', filters.chat_id);
  if (filters.has_media !== undefined) params.set('has_media', String(filters.has_media));
  if (filters.media_type) params.set('media_type', filters.media_type);
  if (filters.is_from_me !== undefined) params.set('is_from_me', String(filters.is_from_me));

  const url = `${BASE_URL}/search?${params.toString()}`;
  const res = signal ? await fetch(url, { signal }) : await fetch(url);
  if (!res.ok) {
    throw new Error(`Search request failed with status ${res.status}`);
  }
  return res.json();
}

export async function fetchChats(
  source?: string,
  query?: string,
  account?: string,
  extra?: Pick<SearchFilters, 'has_media' | 'media_type' | 'is_from_me'>,
  signal?: AbortSignal,
): Promise<ChatSummary[]> {
  const params = new URLSearchParams();
  if (source) params.set('source', source);
  if (account) params.set('account', account);
  if (query) params.set('query', query);
  if (extra?.has_media !== undefined) params.set('has_media', String(extra.has_media));
  if (extra?.media_type) params.set('media_type', extra.media_type);
  if (extra?.is_from_me !== undefined) params.set('is_from_me', String(extra.is_from_me));
  const qs = params.toString();
  const url = qs ? `${BASE_URL}/chats?${qs}` : `${BASE_URL}/chats`;
  const res = signal ? await fetch(url, { signal }) : await fetch(url);
  if (!res.ok) {
    throw new Error(`Failed to fetch chats with status ${res.status}`);
  }
  return res.json();
}

export interface ChatMessagesParams {
  before?: number;
  after?: number;
  around?: number;
}

export async function fetchChatMessages(
  chatId: string,
  limit = 50,
  cursor?: number | ChatMessagesParams,
): Promise<SearchResult[]> {
  const params = new URLSearchParams({ limit: String(limit) });
  if (typeof cursor === 'number') {
    params.set('before', String(cursor));
  } else if (cursor) {
    if (cursor.before !== undefined) params.set('before', String(cursor.before));
    if (cursor.after !== undefined) params.set('after', String(cursor.after));
    if (cursor.around !== undefined) params.set('around', String(cursor.around));
  }
  const res = await fetch(`${BASE_URL}/chats/${encodeURIComponent(chatId)}/messages?${params.toString()}`);
  if (!res.ok) {
    throw new Error(`Failed to fetch chat messages with status ${res.status}`);
  }
  return res.json();
}

export interface ChatParticipant {
  id: string;
  display_name: string | null;
  remote_id: string;
  message_count: number;
}

export async function fetchChatParticipants(chatId: string): Promise<ChatParticipant[]> {
  const res = await fetch(`${BASE_URL}/chats/${encodeURIComponent(chatId)}/participants`);
  if (!res.ok) {
    throw new Error(`Failed to fetch chat participants with status ${res.status}`);
  }
  return res.json();
}

export interface PersonSummary {
  id: string;
  display_name: string | null;
  remote_id: string;
  total_messages: number;
  chat_count: number;
}

export interface PersonChatStat {
  chat_id: string;
  chat_name: string | null;
  source: string;
  message_count: number;
  last_message_at: number;
}

export async function fetchPeople(): Promise<PersonSummary[]> {
  const res = await fetch(`${BASE_URL}/people`);
  if (!res.ok) {
    throw new Error(`Failed to fetch people with status ${res.status}`);
  }
  return res.json();
}

export async function fetchPersonChats(personId: string): Promise<PersonChatStat[]> {
  const res = await fetch(`${BASE_URL}/people/${encodeURIComponent(personId)}/chats`);
  if (!res.ok) {
    throw new Error(`Failed to fetch person chats with status ${res.status}`);
  }
  return res.json();
}

export interface EmbeddingPoint {
  id: string;
  x: number;
  y: number;
  source: string;
  conversation_id: string;
  conversation_name: string | null;
  sender_name: string | null;
  body_preview: string;
  timestamp: number;
}

export async function fetchEmbeddingsProjection(
  source?: string,
  limit = 500,
): Promise<EmbeddingPoint[]> {
  const params = new URLSearchParams();
  if (source) params.set('source', source);
  params.set('limit', String(limit));
  const res = await fetch(`${BASE_URL}/embeddings/projection?${params.toString()}`);
  if (!res.ok) {
    throw new Error(`Failed to fetch embeddings projection (${res.status})`);
  }
  return res.json();
}

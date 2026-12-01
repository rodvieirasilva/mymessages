import type { ChatSummary, SearchResult } from '../types';
import { BASE_URL, fetchJson, fetchJsonWithTotal } from './client';

export interface ChatMessagesParams {
  before?: number;
  after?: number;
  around?: number;
}

export interface ChatParticipant {
  id: string;
  display_name: string | null;
  remote_id: string;
  message_count: number;
}

export async function fetchChats(
  source?: string,
  query?: string,
  account?: string,
  extra?: { has_media?: boolean; media_type?: string; is_from_me?: boolean; limit?: number; offset?: number },
  signal?: AbortSignal,
): Promise<ChatSummary[]> {
  const params = new URLSearchParams();
  if (source) params.set('source', source);
  if (query) params.set('query', query);
  if (account) params.set('account', account);
  if (extra?.has_media !== undefined) params.set('has_media', String(extra.has_media));
  if (extra?.media_type) params.set('media_type', extra.media_type);
  if (extra?.is_from_me !== undefined) params.set('is_from_me', String(extra.is_from_me));
  if (extra?.limit !== undefined) params.set('limit', String(extra.limit));
  if (extra?.offset !== undefined) params.set('offset', String(extra.offset));
  const suffix = params.toString() ? `?${params.toString()}` : '';
  return fetchJson<ChatSummary[]>(`/chats${suffix}`, { signal }, 'Failed to fetch chats');
}

export async function fetchChatsPage(
  source?: string,
  query?: string,
  account?: string,
  extra?: {
    has_media?: boolean;
    media_type?: string;
    is_from_me?: boolean;
    limit?: number;
    offset?: number;
    include_last_message?: boolean;
  },
  signal?: AbortSignal,
): Promise<{ items: ChatSummary[]; total: number | null }> {
  const params = new URLSearchParams();
  if (source) params.set('source', source);
  if (query) params.set('query', query);
  if (account) params.set('account', account);
  if (extra?.has_media !== undefined) params.set('has_media', String(extra.has_media));
  if (extra?.media_type) params.set('media_type', extra.media_type);
  if (extra?.is_from_me !== undefined) params.set('is_from_me', String(extra.is_from_me));
  if (extra?.limit !== undefined) params.set('limit', String(extra.limit));
  if (extra?.offset !== undefined) params.set('offset', String(extra.offset));
  if (extra?.include_last_message !== undefined) {
    params.set('include_last_message', String(extra.include_last_message));
  }
  const suffix = params.toString() ? `?${params.toString()}` : '';
  const { data, total } = await fetchJsonWithTotal<ChatSummary[]>(
    `/chats${suffix}`,
    { signal },
    'Failed to fetch chats',
  );
  return { items: data, total };
}

export async function fetchChatMessages(
  chatId: string,
  limit = 50,
  cursor?: number | ChatMessagesParams,
  signal?: AbortSignal,
): Promise<SearchResult[]> {
  const params = new URLSearchParams({ limit: String(limit) });
  if (typeof cursor === 'number') {
    params.set('before', String(cursor));
  } else if (cursor) {
    if (cursor.before !== undefined) params.set('before', String(cursor.before));
    if (cursor.after !== undefined) params.set('after', String(cursor.after));
    if (cursor.around !== undefined) params.set('around', String(cursor.around));
  }
  return fetchJson<SearchResult[]>(
    `/chats/${encodeURIComponent(chatId)}/messages?${params.toString()}`,
    { signal },
    'Failed to fetch chat messages',
  );
}

export interface ChatInfoParticipant {
  id: string;
  display_name: string | null;
  remote_id: string;
  message_count: number;
  percentage: number;
  first_message_at: number | null;
  last_message_at: number | null;
}

export interface ChatInfo {
  id: string;
  source_id: string;
  account_id: string;
  account_alias: string | null;
  remote_id: string;
  name: string | null;
  is_group: boolean;
  created_at: string | null;
  first_message_at: number | null;
  last_message_at: number | null;
  active_days: number;
  span_days: number;
  total_messages: number;
  sent_messages: number;
  received_messages: number;
  messages_with_media: number;
  total_attachments: number;
  avg_messages_per_active_day: number;
  busiest_day: { date: string; count: number } | null;
  participants: ChatInfoParticipant[];
  media_types: { media_type: string; count: number }[];
  by_hour: { hour: number; count: number }[];
  by_weekday: { weekday: number; count: number }[];
  monthly_activity: { month: string; sent: number; received: number; total: number }[];
}

export async function fetchChatParticipants(
  chatId: string,
  signal?: AbortSignal,
): Promise<ChatParticipant[]> {
  return fetchJson<ChatParticipant[]>(
    `/chats/${encodeURIComponent(chatId)}/participants`,
    { signal },
    'Failed to fetch chat participants',
  );
}

export async function fetchChatInfo(chatId: string, signal?: AbortSignal): Promise<ChatInfo> {
  return fetchJson<ChatInfo>(
    `/chats/${encodeURIComponent(chatId)}/info`,
    { signal },
    'Failed to fetch chat info',
  );
}

export function getAttachmentUrl(id: string): string {
  return `${BASE_URL}/attachments/${encodeURIComponent(id)}`;
}

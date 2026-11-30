import type { ChatSummary, SearchResult } from '../types';
import { BASE_URL, fetchJson } from './client';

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
  extra?: { has_media?: boolean; media_type?: string; is_from_me?: boolean },
  signal?: AbortSignal,
): Promise<ChatSummary[]> {
  const params = new URLSearchParams();
  if (source) params.set('source', source);
  if (query) params.set('query', query);
  if (account) params.set('account', account);
  if (extra?.has_media !== undefined) params.set('has_media', String(extra.has_media));
  if (extra?.media_type) params.set('media_type', extra.media_type);
  if (extra?.is_from_me !== undefined) params.set('is_from_me', String(extra.is_from_me));
  const suffix = params.toString() ? `?${params.toString()}` : '';
  return fetchJson<ChatSummary[]>(`/chats${suffix}`, { signal }, 'Failed to fetch chats');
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
  return fetchJson<SearchResult[]>(
    `/chats/${encodeURIComponent(chatId)}/messages?${params.toString()}`,
    undefined,
    'Failed to fetch chat messages',
  );
}

export async function fetchChatParticipants(chatId: string): Promise<ChatParticipant[]> {
  return fetchJson<ChatParticipant[]>(
    `/chats/${encodeURIComponent(chatId)}/participants`,
    undefined,
    'Failed to fetch chat participants',
  );
}

export function getAttachmentUrl(id: string): string {
  return `${BASE_URL}/attachments/${encodeURIComponent(id)}`;
}

import type { PersonChatStat, PersonProfile, PersonSummary } from '../types';
import { fetchJson, fetchJsonWithTotal } from './client';

export type PeopleSort = 'messages' | 'name' | 'chats';

export interface PeopleParams {
  account?: string;
  source?: string;
  query?: string;
  sort?: PeopleSort;
  limit?: number;
  offset?: number;
}

export interface PeoplePageResult {
  items: PersonSummary[];
  total: number | null;
}

function buildQs(params?: PeopleParams): string {
  const qs = new URLSearchParams();
  if (params?.account) qs.set('account', params.account);
  if (params?.source) qs.set('source', params.source);
  if (params?.query?.trim()) qs.set('query', params.query.trim());
  if (params?.sort) qs.set('sort', params.sort);
  if (params?.limit !== undefined) qs.set('limit', String(params.limit));
  if (params?.offset !== undefined) qs.set('offset', String(params.offset));
  return qs.toString() ? `?${qs.toString()}` : '';
}

export async function fetchPeople(params?: PeopleParams): Promise<PersonSummary[]> {
  return fetchJson<PersonSummary[]>(`/people${buildQs(params)}`, undefined, 'Failed to fetch people');
}

export async function fetchPeoplePage(
  params?: PeopleParams & { signal?: AbortSignal },
): Promise<PeoplePageResult> {
  const { data, total } = await fetchJsonWithTotal<PersonSummary[]>(
    `/people${buildQs(params)}`,
    { signal: params?.signal },
    'Failed to fetch people',
  );
  return { items: data, total };
}

export async function fetchPersonProfile(
  personId: string,
  params?: { account?: string; source?: string; include_chats?: boolean; chats_limit?: number; signal?: AbortSignal },
): Promise<PersonProfile> {
  const qs = new URLSearchParams();
  if (params?.account) qs.set('account', params.account);
  if (params?.source) qs.set('source', params.source);
  if (params?.include_chats) qs.set('include_chats', 'true');
  if (params?.chats_limit !== undefined) qs.set('chats_limit', String(params.chats_limit));
  const suffix = qs.toString() ? `?${qs.toString()}` : '';
  return fetchJson<PersonProfile>(
    `/people/${encodeURIComponent(personId)}${suffix}`,
    { signal: params?.signal },
    'Failed to fetch person profile',
  );
}

export async function fetchPersonChats(
  personId: string,
  params?: PeopleParams,
): Promise<PersonChatStat[]> {
  return fetchJson<PersonChatStat[]>(
    `/people/${encodeURIComponent(personId)}/chats${buildQs(params)}`,
    undefined,
    'Failed to fetch person chats',
  );
}

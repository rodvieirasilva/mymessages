import type { PersonChatStat, PersonProfile, PersonSummary } from '../types';
import { fetchJson } from './client';

export interface PeopleParams {
  account?: string;
  source?: string;
  query?: string;
  limit?: number;
  offset?: number;
}

function buildQs(params?: PeopleParams): string {
  const qs = new URLSearchParams();
  if (params?.account) qs.set('account', params.account);
  if (params?.source) qs.set('source', params.source);
  if (params?.query?.trim()) qs.set('query', params.query.trim());
  if (params?.limit !== undefined) qs.set('limit', String(params.limit));
  if (params?.offset !== undefined) qs.set('offset', String(params.offset));
  return qs.toString() ? `?${qs.toString()}` : '';
}

export async function fetchPeople(params?: PeopleParams): Promise<PersonSummary[]> {
  return fetchJson<PersonSummary[]>(`/people${buildQs(params)}`, undefined, 'Failed to fetch people');
}

export async function fetchPersonProfile(
  personId: string,
  params?: { account?: string; source?: string },
): Promise<PersonProfile> {
  return fetchJson<PersonProfile>(
    `/people/${encodeURIComponent(personId)}${buildQs(params)}`,
    undefined,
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

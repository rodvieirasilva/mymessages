import type {
  GlobalSearchResponse,
  SearchFacets,
  SearchFilters,
  SearchResult,
} from '../types';
import { fetchJson } from './client';

function buildSearchParams(
  filters: SearchFilters,
  limit = 100,
  offset = 0,
): URLSearchParams {
  const params = new URLSearchParams({ limit: String(limit) });
  if (offset > 0) params.set('offset', String(offset));
  if (filters.query.trim()) params.set('query', filters.query.trim());
  if (filters.source) params.set('source', filters.source);
  if (filters.account) params.set('account', filters.account);
  if (filters.chat_id) params.set('chat_id', filters.chat_id);
  if (filters.sender_id) params.set('sender_id', filters.sender_id);
  if (filters.media_type) params.set('media_type', filters.media_type);
  if (filters.has_media !== undefined) params.set('has_media', String(filters.has_media));
  if (filters.is_from_me !== undefined) params.set('is_from_me', String(filters.is_from_me));
  if (filters.from_date) params.set('from_date', filters.from_date);
  if (filters.to_date) params.set('to_date', filters.to_date);
  if (filters.mode && filters.mode !== 'keyword') params.set('mode', filters.mode);
  return params;
}

export async function searchMessages(
  filters: SearchFilters,
  signal?: AbortSignal,
  limit = 100,
  offset = 0,
): Promise<SearchResult[]> {
  const params = buildSearchParams(filters, limit, offset);
  return fetchJson<SearchResult[]>(
    `/search?${params.toString()}`,
    { signal },
    'Search failed',
  );
}

export async function fetchSearchFacets(
  filters: SearchFilters,
  signal?: AbortSignal,
): Promise<SearchFacets> {
  const params = buildSearchParams(filters, 100);
  return fetchJson<SearchFacets>(
    `/search/facets?${params.toString()}`,
    { signal },
    'Failed to fetch search facets',
  );
}

export async function fetchGlobalSearch(
  filters: SearchFilters,
  limit = 8,
  signal?: AbortSignal,
  includeFacets = false,
): Promise<GlobalSearchResponse> {
  const params = buildSearchParams(filters, limit);
  if (includeFacets) params.set('include_facets', 'true');
  return fetchJson<GlobalSearchResponse>(
    `/search/global?${params.toString()}`,
    { signal },
    'Global search failed',
  );
}

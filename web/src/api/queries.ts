import type { SearchFilters } from '../types';

export const queryKeys = {
  health: ['health'] as const,
  bootstrap: ['bootstrap'] as const,
  ingestion: ['ingestion-status'] as const,
  accounts: ['accounts'] as const,
  accountTree: ['account-tree'] as const,
  stats: (account?: string) => ['stats', account ?? 'all'] as const,
  statsActivity: (account?: string) => ['stats-activity', account ?? 'all'] as const,
  chats: (filters: SearchFilters, chatQuery?: string) =>
    [
      'chats',
      filters.source ?? 'all',
      filters.account ?? 'all',
      chatQuery ?? '',
      filters.has_media ?? null,
      filters.media_type ?? 'all',
      filters.is_from_me ?? null,
    ] as const,
  chatMessages: (chatId?: string, anchorTs?: number) =>
    ['chat-messages', chatId ?? '', anchorTs ?? null] as const,
  chatParticipants: (chatId?: string) => ['chat-participants', chatId ?? ''] as const,
  chatInfo: (chatId?: string) => ['chat-info', chatId ?? ''] as const,
  search: (filters: SearchFilters) => ['search', filters] as const,
  searchGlobal: (filters: SearchFilters, limit = 8) => ['search-global', filters, limit] as const,
  searchFacets: (filters: SearchFilters) => ['search-facets', filters] as const,
  people: (account?: string, query?: string, sort = 'messages') =>
    ['people', account ?? 'all', query ?? '', sort] as const,
  personProfile: (personId?: string, account?: string) =>
    ['person-profile', personId ?? '', account ?? 'all'] as const,
  personChats: (personId?: string, account?: string) =>
    ['person-chats', personId ?? '', account ?? 'all'] as const,
  embeddings: (limit: number, account?: string) => ['embeddings', limit, account ?? 'all'] as const,
};

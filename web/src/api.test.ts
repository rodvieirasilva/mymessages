import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  fetchAccounts,
  fetchAccountTree,
  fetchActivityStats,
  fetchChatInfo,
  fetchChatMessages,
  fetchChatParticipants,
  fetchChats,
  fetchChatsPage,
  fetchEmbeddingsProjection,
  fetchGlobalSearch,
  fetchHealth,
  fetchIngestionStatus,
  fetchPeople,
  fetchPeoplePage,
  fetchPersonChats,
  fetchPersonProfile,
  fetchSearchFacets,
  fetchStats,
  getAttachmentUrl,
  searchMessages,
  setAccountAlias,
} from './api';

describe('api module', () => {
  const originalFetch = globalThis.fetch;

  beforeEach(() => {
    globalThis.fetch = vi.fn();
  });

  afterEach(() => {
    globalThis.fetch = originalFetch;
  });

  it('surfaces RFC 9457 problem details in API errors', async () => {
    (globalThis.fetch as any).mockResolvedValueOnce({
      ok: false,
      status: 403,
      headers: { get: () => 'application/problem+json' },
      json: async () => ({ title: 'Forbidden', detail: 'adapter is disabled', status: 403 }),
    });
    await expect(searchMessages({ query: 'x' })).rejects.toThrow('adapter is disabled');
  });

  it('builds attachment url', () => {
    expect(getAttachmentUrl('att_123/xyz')).toBe('/v1/attachments/att_123%2Fxyz');
  });

  it('fetches health & ingestion status safely', async () => {
    (globalThis.fetch as any).mockResolvedValueOnce({ status: 404, ok: false });
    expect(await fetchHealth()).toEqual({ status: 'ok' });

    (globalThis.fetch as any).mockResolvedValueOnce({
      status: 503,
      ok: false,
      json: async () => ({ status: 'loading', phase: 'opening_database' }),
    });
    expect((await fetchHealth()).status).toBe('loading');

    (globalThis.fetch as any).mockResolvedValueOnce({ ok: false, status: 500 });
    expect((await fetchIngestionStatus()).active).toBe(false);
  });

  it('fetches accounts list and updates alias', async () => {
    (globalThis.fetch as any).mockResolvedValueOnce({
      ok: true,
      json: async () => [{ id: 'phone_a', name: 'phone_a', display_name: 'Alex', sources: ['whatsapp'], message_count: 3, chat_count: 1 }],
    });
    const accounts = await fetchAccounts();
    expect(accounts[0].display_name).toBe('Alex');

    (globalThis.fetch as any).mockResolvedValueOnce({
      ok: true,
      json: async () => ({ account_id: 'phone_a', alias: 'Alex' }),
    });
    const saved = await setAccountAlias('phone_a', 'Alex');
    expect(saved.alias).toBe('Alex');

    (globalThis.fetch as any).mockResolvedValueOnce({
      ok: true,
      json: async () => [{ id: 'alex', node_type: 'group', label: 'Alex', message_count: 3, chat_count: 1, children: [] }],
    });
    const tree = await fetchAccountTree();
    expect(tree[0].node_type).toBe('group');

    (globalThis.fetch as any).mockResolvedValueOnce({ ok: false, status: 500 });
    await expect(fetchAccounts()).rejects.toThrow('Failed to fetch accounts with status 500');
  });

  it('calls search, facets, and global search endpoints', async () => {
    (globalThis.fetch as any).mockResolvedValueOnce({ ok: true, json: async () => [{ id: 'm1' }] });
    const res = await searchMessages({ query: 'hello', account: 'alex', sender_id: 'alice' });
    expect(res).toEqual([{ id: 'm1' }]);

    (globalThis.fetch as any).mockResolvedValueOnce({ ok: true, json: async () => ({ total_matches: 2 }) });
    const facets = await fetchSearchFacets({ query: 'hello' });
    expect(facets.total_matches).toBe(2);

    (globalThis.fetch as any).mockResolvedValueOnce({ ok: true, json: async () => ({ messages: [], chats: [], people: [] }) });
    const glob = await fetchGlobalSearch({ query: 'hello' }, 5);
    expect(glob.people).toEqual([]);

    (globalThis.fetch as any).mockResolvedValueOnce({ ok: false, status: 500 });
    await expect(searchMessages({ query: 'fail' })).rejects.toThrow('Search failed with status 500');
  });

  it('fetches chats, messages with bidirectional cursors, and participants', async () => {
    (globalThis.fetch as any).mockResolvedValueOnce({ ok: true, json: async () => [{ id: 'c1' }] });
    expect(await fetchChats('whatsapp', 'Alice', 'phone_a')).toEqual([{ id: 'c1' }]);

    (globalThis.fetch as any).mockResolvedValueOnce({ ok: true, json: async () => [{ id: 'm1' }] });
    await fetchChatMessages('c1', 20, { around: 1700000000 });
    expect(globalThis.fetch).toHaveBeenCalledWith(
      '/v1/chats/c1/messages?limit=20&around=1700000000',
      expect.objectContaining({ signal: expect.any(AbortSignal) }),
    );

    (globalThis.fetch as any).mockResolvedValueOnce({ ok: true, json: async () => [{ id: 'm2' }] });
    await fetchChatMessages('c1', 50, { after: 1700000000 });
    expect(globalThis.fetch).toHaveBeenCalledWith(
      '/v1/chats/c1/messages?limit=50&after=1700000000',
      expect.objectContaining({ signal: expect.any(AbortSignal) }),
    );

    (globalThis.fetch as any).mockResolvedValueOnce({
      ok: true,
      headers: new Headers({ 'x-total-count': '25' }),
      json: async () => [{ id: 'c1' }],
    });
    expect(await fetchChatsPage('whatsapp', undefined, 'alex', { limit: 50, offset: 0 })).toEqual({
      items: [{ id: 'c1' }],
      total: 25,
    });

    (globalThis.fetch as any).mockResolvedValueOnce({ ok: true, json: async () => [{ id: 'p1' }] });
    expect(await fetchChatParticipants('c1')).toEqual([{ id: 'p1' }]);

    (globalThis.fetch as any).mockResolvedValueOnce({ ok: true, json: async () => ({ id: 'c1', total_messages: 42 }) });
    expect((await fetchChatInfo('c1')).total_messages).toBe(42);
  });

  it('fetches people, stats, and embeddings', async () => {
    (globalThis.fetch as any).mockResolvedValueOnce({ ok: true, json: async () => [{ id: 'p1' }] });
    expect(await fetchPeople({ account: 'alex', query: 'Alice' })).toEqual([{ id: 'p1' }]);

    (globalThis.fetch as any).mockResolvedValueOnce({
      ok: true,
      headers: new Headers({ 'x-total-count': '12' }),
      json: async () => [{ id: 'p1' }],
    });
    expect(await fetchPeoplePage({ account: 'alex', sort: 'name', limit: 1, offset: 0 })).toEqual({
      items: [{ id: 'p1' }],
      total: 12,
    });

    (globalThis.fetch as any).mockResolvedValueOnce({ ok: true, json: async () => ({ id: 'p1', sources: ['whatsapp'] }) });
    expect((await fetchPersonProfile('p1', { account: 'alex' })).id).toBe('p1');

    (globalThis.fetch as any).mockResolvedValueOnce({ ok: true, json: async () => [{ chat_id: 'c1' }] });
    expect(await fetchPersonChats('p1')).toEqual([{ chat_id: 'c1' }]);

    (globalThis.fetch as any).mockResolvedValueOnce({ ok: true, json: async () => ({ total_messages: 10 }) });
    expect((await fetchStats('alex')).total_messages).toBe(10);

    (globalThis.fetch as any).mockResolvedValueOnce({ ok: true, json: async () => [{ month: '2026-11' }] });
    expect(await fetchActivityStats({ account: 'alex', limit: 6 })).toEqual([{ month: '2026-11' }]);

    (globalThis.fetch as any).mockResolvedValueOnce({ ok: true, json: async () => [] });
    expect(await fetchEmbeddingsProjection('whatsapp', 100)).toEqual([]);
  });
});

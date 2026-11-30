import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { GlobalSearchPage } from './GlobalSearchPage';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe('GlobalSearchPage', () => {
  it('renders People, Chats, Messages tabs and active filters', async () => {
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input) => {
      const url = String(input);
      if (url.includes('/search/facets')) {
        return {
          ok: true,
          json: async () => ({
            total_matches: 1,
            chats: [{ id: 'c1', name: 'Project Chat', count: 1 }],
            senders: [{ id: 'p1', name: 'Alice', remote_id: '5511', count: 1 }],
            sources: [{ value: 'whatsapp', count: 1 }],
            media_types: [],
            directions: { sent: 0, received: 1 },
          }),
        } as Response;
      }
      return {
        ok: true,
        json: async () => ({
          people: [{ id: 'p1', display_name: 'Alice', remote_id: '5511', total_messages: 5, chat_count: 1 }],
          chats: [{ id: 'c1', source_id: 'whatsapp', account_id: 'alex', remote_id: 'g1', name: 'Project Chat', is_group: false, message_count: 10, last_message: 'test', last_timestamp: 1700000000 }],
          messages: [{ id: 'm1', source: 'whatsapp', account: 'alex', conversation_id: 'c1', conversation_name: 'Project Chat', sender_id: 'p1', sender_name: 'Alice', timestamp: 1700000000, body: 'test message', eml_path: '', has_attachments: false, is_from_me: false, snippet: null, attachments: [] }],
        }),
      } as Response;
    });

    const onTabChange = vi.fn();
    const onFiltersChange = vi.fn();
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={qc}>
        <GlobalSearchPage
          filters={{ query: 'test', chat_id: 'c1' }}
          tab="all"
          onTabChange={onTabChange}
          onFiltersChange={onFiltersChange}
        />
      </QueryClientProvider>,
    );

    expect(await screen.findByTestId('search-person-p1')).toBeTruthy();
    expect(screen.getByTestId('search-chat-c1')).toBeTruthy();
    expect(screen.getByTestId('view-in-chat-link')).toBeTruthy();

    fireEvent.click(screen.getByTestId('search-tab-people'));
    expect(onTabChange).toHaveBeenCalledWith('people');

    fireEvent.click(screen.getByTestId('active-filter-chip'));
    await waitFor(() => expect(onFiltersChange).toHaveBeenCalledWith({ chat_id: undefined }));
  });
});

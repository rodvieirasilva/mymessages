import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PeoplePage } from './PeoplePage';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function renderPeople() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <PeoplePage account="alex" />
    </QueryClientProvider>,
  );
}

describe('PeoplePage', () => {
  it('renders contacts and loads clickable profile & chats using data-testid selectors', async () => {
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input) => {
      const url = String(input);
      if (url.includes('/people/p1/chats')) {
        return {
          ok: true,
          json: async () => [
            {
              chat_id: 'c1',
              chat_name: 'Family Group',
              source: 'whatsapp',
              message_count: 42,
              last_message_at: 1700000000,
            },
          ],
        } as Response;
      }
      if (url.includes('/people/p1')) {
        return {
          ok: true,
          json: async () => ({
            id: 'p1',
            display_name: 'Alice',
            remote_id: '5511999999999',
            total_messages: 42,
            chat_count: 1,
            first_seen: 1690000000,
            last_seen: 1700000000,
            sources: ['whatsapp'],
          }),
        } as Response;
      }
      const isSecondPage = url.includes('offset=1');
      return {
        ok: true,
        headers: new Headers({ 'x-total-count': '2' }),
        json: async () =>
          isSecondPage
            ? [
                {
                  id: 'p2',
                  display_name: 'Carolina',
                  remote_id: '5511888888888',
                  total_messages: 15,
                  chat_count: 1,
                },
              ]
            : [
                {
                  id: 'p1',
                  display_name: 'Alice',
                  remote_id: '5511999999999',
                  total_messages: 42,
                  chat_count: 1,
                },
              ],
      } as Response;
    });

    renderPeople();
    const aliceBtn = await screen.findByTestId('person-item-p1');
    expect(screen.getByTestId('people-count-header').textContent).toContain('1 / 2');
    const loadMore = screen.getByTestId('people-load-more');
    fireEvent.click(loadMore);
    expect(await screen.findByTestId('person-item-p2')).toBeTruthy();

    fireEvent.click(aliceBtn);
    expect(await screen.findByTestId('person-profile')).toBeTruthy();
    await waitFor(() => expect(screen.getByTestId('person-chat-link-c1')).toBeTruthy());
    fireEvent.click(screen.getByTestId('person-back-button'));
  });
});

import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PeoplePage } from './PeoplePage';

function renderPeople() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <PeoplePage />
    </QueryClientProvider>,
  );
}

describe('PeoplePage', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('renders contacts and loads clickable chats when a person is clicked', async () => {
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
      return {
        ok: true,
        json: async () => [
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
    const aliceBtn = await screen.findByText('Alice');
    fireEvent.click(aliceBtn);
    await waitFor(() => expect(screen.getByText('Family Group')).toBeTruthy());
    expect(screen.getAllByText('42 msgs').length).toBe(2);
  });
});

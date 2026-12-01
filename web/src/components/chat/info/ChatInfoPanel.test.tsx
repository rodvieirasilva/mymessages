import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ChatInfo } from '../../../api';
import { ChatInfoPanel } from './ChatInfoPanel';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const SAMPLE_INFO: ChatInfo = {
  id: 'chat_1',
  source_id: 'whatsapp',
  account_id: 'alex_phone',
  account_alias: 'Alex Phone',
  remote_id: 'group_123@g.us',
  name: 'Engineering Core',
  is_group: true,
  created_at: '2024-01-10 12:00:00',
  first_message_at: 1704888000,
  last_message_at: 1710002400,
  active_days: 42,
  span_days: 60,
  total_messages: 100,
  sent_messages: 40,
  received_messages: 60,
  messages_with_media: 12,
  total_attachments: 15,
  avg_messages_per_active_day: 2.4,
  busiest_day: { date: '2024-02-14', count: 18 },
  participants: [
    { id: 'p1', display_name: 'Alice', remote_id: '5511', message_count: 65, percentage: 65, first_message_at: 1704888000, last_message_at: 1710002400 },
    { id: 'p2', display_name: 'Carolina', remote_id: '5512', message_count: 35, percentage: 35, first_message_at: 1704889000, last_message_at: 1710002000 },
  ],
  media_types: [
    { media_type: 'image', count: 10 },
    { media_type: 'document', count: 5 },
  ],
  by_hour: Array.from({ length: 24 }, (_, hour) => ({ hour, count: hour === 14 ? 20 : 1 })),
  by_weekday: Array.from({ length: 7 }, (_, weekday) => ({ weekday, count: weekday === 2 ? 30 : 5 })),
  monthly_activity: [{ month: '2024-02', sent: 20, received: 30, total: 50 }],
};

describe('ChatInfoPanel', () => {
  it('renders overview, participants pie chart, and activity charts', async () => {
    vi.spyOn(globalThis, 'fetch').mockResolvedValue({
      ok: true,
      status: 200,
      json: async () => SAMPLE_INFO,
    } as Response);

    const onClose = vi.fn();
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={qc}>
        <ChatInfoPanel chatId="chat_1" open onClose={onClose} />
      </QueryClientProvider>,
    );

    expect(await screen.findByTestId('chat-info-overview')).toBeTruthy();
    expect(screen.getByTestId('chat-info-overview').textContent).toContain('Alex Phone');
    expect(screen.getByTestId('chat-info-overview').textContent).toContain('2024-02-14');

    fireEvent.click(screen.getByTestId('chat-info-tab-participants'));
    expect(screen.getByTestId('chat-participants-pie')).toBeTruthy();
    expect(screen.getByTestId('chat-info-participant-p1').textContent).toContain('65%');

    fireEvent.click(screen.getByTestId('chat-info-tab-activity'));
    expect(screen.getByTestId('chat-info-activity')).toBeTruthy();
    expect(screen.getByTestId('chat-media-pie')).toBeTruthy();

    fireEvent.click(screen.getByTestId('chat-info-close'));
    expect(onClose).toHaveBeenCalled();
  });
});

import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DynamicFacets } from './DynamicFacets';

afterEach(cleanup);

describe('DynamicFacets', () => {
  it('renders In Chat, From, Source, Media, and Direction chips and triggers updates', () => {
    const onChange = vi.fn();
    render(
      <DynamicFacets
        facets={{
          total_matches: 15,
          chats: [{ id: 'c1', name: 'Engineering', count: 10 }],
          senders: [{ id: 's1', name: 'Alice', remote_id: '5511', count: 8 }],
          sources: [{ value: 'whatsapp', count: 15 }],
          media_types: [{ value: 'image', count: 3 }],
          directions: { sent: 5, received: 10 },
        }}
        filters={{ query: 'test' }}
        onChange={onChange}
      />,
    );

    expect(screen.getByTestId('dynamic-facets')).toBeTruthy();
    fireEvent.click(screen.getByTestId('facet-chat-c1'));
    expect(onChange).toHaveBeenCalledWith({ chat_id: 'c1' });

    fireEvent.click(screen.getByTestId('facet-sender-s1'));
    expect(onChange).toHaveBeenCalledWith({ sender_id: 's1' });

    fireEvent.click(screen.getByTestId('facet-media-image'));
    expect(onChange).toHaveBeenCalledWith({ media_type: 'image', has_media: true });

    fireEvent.click(screen.getByTestId('facet-dir-sent'));
    expect(onChange).toHaveBeenCalledWith({ is_from_me: true });
  });
});

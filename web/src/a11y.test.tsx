import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, render, screen } from '@testing-library/react';
import axe from 'axe-core';
import { BarChart3 } from 'lucide-react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PageHeader } from './components/layout/PageHeader';
import { MessageCard } from './components/MessageCard';
import { EmptyState, ErrorState, LoadingSpinner } from './components/ui/States';
import { DashboardPage } from './routes/DashboardPage';
import { GlobalSearchPage } from './routes/GlobalSearchPage';
import { PeoplePage } from './routes/PeoplePage';

vi.mock('./api', async () => {
  const actual = await vi.importActual<typeof import('./api')>('./api');
  return {
    ...actual,
    fetchStats: vi.fn(),
    fetchActivityStats: vi.fn(),
    fetchPeoplePage: vi.fn(),
    fetchGlobalSearch: vi.fn(),
    fetchSearchFacets: vi.fn(),
  };
});

import * as api from './api';

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

async function expectNoA11yViolations(container: HTMLElement) {
  const results = await axe.run(container, {
    rules: {
      // jsdom does not compute layout/CSS color contrast; test structural & ARIA WCAG rules
      'color-contrast': { enabled: false },
    },
  });
  expect(results.violations).toEqual([]);
}

function makeClient() {
  return new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
}

describe('WCAG Accessibility (axe-core) & Query Loading/Error States', () => {
  it('PageHeader, MessageCard, and States have zero axe violations', async () => {
    const { container } = render(
      <main>
        <PageHeader
          icon={<BarChart3 className="h-4 w-4" />}
          title="Messages"
          subtitle="Recent messages across vault"
          badge="50+"
        />
        <LoadingSpinner label="Loading vault..." />
        <EmptyState title="Nothing here" subtitle="Try another filter." />
        <ErrorState message="Request timed out." onRetry={() => {}} />
        <MessageCard
          msg={{
            id: 'm1',
            source: 'whatsapp',
            account: 'phone_a',
            conversation_id: 'c1',
            conversation_name: 'Alice',
            sender_name: 'Alice',
            timestamp: 1700000000,
            body: 'Accessible message card',
            is_from_me: false,
            has_attachments: false,
            eml_path: '',
            snippet: '',
            attachments: [],
          }}
        />
      </main>,
    );
    await expectNoA11yViolations(container);
  });

  it('GlobalSearchPage shows prompt without filters and renders error state on failure with zero axe violations', async () => {
    const qc1 = makeClient();
    const { container: c1 } = render(
      <QueryClientProvider client={qc1}>
        <GlobalSearchPage
          filters={{ query: '' }}
          tab="all"
          onTabChange={() => {}}
          onFiltersChange={() => {}}
        />
      </QueryClientProvider>,
    );
    expect(screen.getByTestId('search-prompt-state')).toBeTruthy();
    expect(api.fetchGlobalSearch).not.toHaveBeenCalled();
    await expectNoA11yViolations(c1);
    cleanup();

    vi.mocked(api.fetchGlobalSearch).mockRejectedValueOnce(new Error('Search backend timeout'));
    const qc2 = makeClient();
    const { container: c2 } = render(
      <QueryClientProvider client={qc2}>
        <GlobalSearchPage
          filters={{ query: 'invoice' }}
          tab="all"
          onTabChange={() => {}}
          onFiltersChange={() => {}}
        />
      </QueryClientProvider>,
    );
    expect(await screen.findByText('Search backend timeout')).toBeTruthy();
    await expectNoA11yViolations(c2);
  });

  it('DashboardPage & PeoplePage render accessible loading and error states', async () => {
    vi.mocked(api.fetchStats).mockRejectedValueOnce(new Error('Stats DB unavailable'));
    const qc1 = makeClient();
    const { container: c1 } = render(
      <QueryClientProvider client={qc1}>
        <DashboardPage />
      </QueryClientProvider>,
    );
    expect(await screen.findByText('Failed to load vault statistics.')).toBeTruthy();
    await expectNoA11yViolations(c1);
    cleanup();

    vi.mocked(api.fetchPeoplePage).mockRejectedValueOnce(new Error('People query failed'));
    const qc2 = makeClient();
    const { container: c2 } = render(
      <QueryClientProvider client={qc2}>
        <PeoplePage />
      </QueryClientProvider>,
    );
    expect(await screen.findByText('People query failed')).toBeTruthy();
    await expectNoA11yViolations(c2);
  });
});

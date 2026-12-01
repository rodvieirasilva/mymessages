import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { BootGate } from './BootGate';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe('BootGate', () => {
  it('shows splashscreen while health returns loading', async () => {
    vi.spyOn(globalThis, 'fetch').mockResolvedValue({
      ok: true,
      status: 200,
      headers: new Headers({ 'content-type': 'application/json' }),
      json: async () => ({ status: 'loading', phase: 'opening_database', elapsed_ms: 4200 }),
    } as Response);

    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={qc}>
        <BootGate>
          <div data-testid="app-ready">Ready</div>
        </BootGate>
      </QueryClientProvider>,
    );

    const elapsed = await screen.findByTestId('boot-splash-elapsed');
    expect(elapsed.textContent).toContain('4s');
    expect(screen.getByTestId('boot-splash-progress')).toBeTruthy();
  });

  it('keeps splashscreen until accounts and account tree finish loading', async () => {
    let resolveAccounts!: (v: Response) => void;
    const accountsPending = new Promise<Response>((r) => {
      resolveAccounts = r;
    });

    vi.spyOn(globalThis, 'fetch').mockImplementation((input) => {
      const url = String(input);
      if (url.includes('/health')) {
        return Promise.resolve({
          ok: true,
          status: 200,
          headers: new Headers({ 'content-type': 'application/json' }),
          json: async () => ({ status: 'ok' }),
        } as Response);
      }
      if (url.includes('/accounts/tree')) {
        return Promise.resolve({
          ok: true,
          status: 200,
          headers: new Headers({ 'content-type': 'application/json' }),
          json: async () => [],
        } as Response);
      }
      return accountsPending;
    });

    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={qc}>
        <BootGate>
          <div data-testid="app-ready">Ready</div>
        </BootGate>
      </QueryClientProvider>,
    );

    await waitFor(() => {
      expect(screen.getByTestId('boot-splash-phase').textContent).toContain('Loading accounts');
    });

    resolveAccounts({
      ok: true,
      status: 200,
      headers: new Headers({ 'content-type': 'application/json' }),
      json: async () => [],
    } as Response);

    expect(await screen.findByTestId('app-ready')).toBeTruthy();
  });
});

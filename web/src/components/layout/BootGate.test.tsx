import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fetchHealth } from '../../api/health';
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

    const qc = new QueryClient({ defaultOptions: { queries: { retry: false, retryDelay: 0 } } });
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

    const qc = new QueryClient({ defaultOptions: { queries: { retry: false, retryDelay: 0 } } });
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

  it('shows unreachable server error and recovers when clicking retry', async () => {
    let serverUp = false;
    vi.spyOn(globalThis, 'fetch').mockImplementation((input) => {
      const url = String(input);
      if (!serverUp) {
        return Promise.reject(new TypeError('Failed to fetch'));
      }
      if (url.includes('/health')) {
        return Promise.resolve({
          ok: true,
          status: 200,
          headers: new Headers({ 'content-type': 'application/json' }),
          json: async () => ({ status: 'ok' }),
        } as Response);
      }
      return Promise.resolve({
        ok: true,
        status: 200,
        headers: new Headers({ 'content-type': 'application/json' }),
        json: async () => ({
          status: 'ok',
          version: '0.5.0',
          build_time: 'now',
          commit: 'abc',
          accounts: [],
          tree: [],
          ingestion: { active: false, phase: 'idle', scanned_total: 0, processed: 0, newly_indexed: 0, last_completed_at: null },
        }),
      } as Response);
    });

    const qc = new QueryClient({ defaultOptions: { queries: { retry: false, retryDelay: 0 } } });
    render(
      <QueryClientProvider client={qc}>
        <BootGate>
          <div data-testid="app-ready">Ready</div>
        </BootGate>
      </QueryClientProvider>,
    );

    const err = await screen.findByTestId('boot-splash-error');
    expect(err.textContent).toContain('Unable to reach the mymessages server');
    expect(screen.queryByTestId('app-ready')).toBeNull();

    serverUp = true;
    fireEvent.click(screen.getByTestId('boot-splash-retry'));
    expect(await screen.findByTestId('app-ready')).toBeTruthy();
  });

  it('aborts fetchHealth with timeout error when server hangs', async () => {
    vi.spyOn(globalThis, 'fetch').mockImplementation((_input, init) => {
      return new Promise<Response>((_resolve, reject) => {
        init?.signal?.addEventListener('abort', () => {
          reject(new DOMException('Aborted', 'AbortError'));
        });
      });
    });

    await expect(fetchHealth(25)).rejects.toThrow('Server connection timed out');
  });
});

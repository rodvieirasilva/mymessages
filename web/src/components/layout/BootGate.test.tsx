import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, render, screen } from '@testing-library/react';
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

    const splash = await screen.findByTestId('boot-splash');
    expect(splash).toBeTruthy();
    expect(screen.getByTestId('boot-splash-elapsed').textContent).toContain('4s');
  });

  it('mounts app content when health returns ok', async () => {
    vi.spyOn(globalThis, 'fetch').mockResolvedValue({
      ok: true,
      status: 200,
      headers: new Headers({ 'content-type': 'application/json' }),
      json: async () => ({ status: 'ok' }),
    } as Response);

    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={qc}>
        <BootGate>
          <div data-testid="app-ready">Ready</div>
        </BootGate>
      </QueryClientProvider>,
    );

    expect(await screen.findByTestId('app-ready')).toBeTruthy();
  });
});

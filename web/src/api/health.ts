import type { AccountSummary, AccountTreeNode, HealthStatus } from '../types';
import { BASE_URL } from './client';
import type { IngestionStatus } from './stats';

export interface UpdateStatus {
  current_version: string;
  latest_version?: string | null;
  update_available: boolean;
  release_url: string;
  repo_url: string;
}

export interface BootstrapResponse {
  status: string;
  version: string;
  build_time: string;
  commit: string;
  accounts: AccountSummary[];
  tree: AccountTreeNode[];
  ingestion: IngestionStatus;
  update?: UpdateStatus;
}

export async function fetchBootstrap(): Promise<BootstrapResponse | null> {
  const res = await fetch(`${BASE_URL}/bootstrap`);
  if (!res.ok) return null;
  const ct = res.headers.get('content-type') || '';
  if (!ct.includes('application/json')) return null;
  return res.json();
}

export async function fetchHealth(timeoutMs = 8000): Promise<HealthStatus> {
  const controller = typeof AbortController !== 'undefined' ? new AbortController() : undefined;
  const timer = controller ? setTimeout(() => controller.abort(), timeoutMs) : undefined;
  let res: Response;
  try {
    res = await fetch(`${BASE_URL}/health`, controller ? { signal: controller.signal } : undefined);
  } catch (err) {
    if (controller?.signal.aborted) {
      throw new Error('Server connection timed out');
    }
    throw err;
  } finally {
    if (timer !== undefined) clearTimeout(timer);
  }
  if (res.status === 404) {
    return { status: 'ok' };
  }
  if (!res.ok) {
    if (res.status === 503) {
      try {
        return (await res.json()) as HealthStatus;
      } catch {
        return { status: 'loading', phase: 'opening_database' };
      }
    }
    return { status: 'ok' };
  }
  const ct = res.headers.get('content-type') || '';
  if (!ct.includes('application/json')) {
    return { status: 'ok' };
  }
  return res.json();
}

export async function fetchIngestionStatus(): Promise<IngestionStatus> {
  const res = await fetch(`${BASE_URL}/ingestion/status`);
  if (!res.ok) {
    return {
      active: false,
      phase: 'idle',
      scanned_total: 0,
      processed: 0,
      newly_indexed: 0,
      last_completed_at: null,
    };
  }
  return res.json();
}

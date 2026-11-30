import type { HealthStatus } from '../types';
import { BASE_URL } from './client';
import type { IngestionStatus } from './stats';

export async function fetchHealth(): Promise<HealthStatus> {
  const res = await fetch(`${BASE_URL}/health`);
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

export const BASE_URL = '/v1';

export class ApiError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

export async function fetchJson<T>(
  path: string,
  init?: RequestInit,
  fallbackMsg = 'Request failed',
): Promise<T> {
  const res = await fetch(`${BASE_URL}${path}`, init);
  if (!res.ok) {
    throw new ApiError(res.status, `${fallbackMsg} with status ${res.status}`);
  }
  return res.json();
}

export async function fetchJsonWithTotal<T>(
  path: string,
  init?: RequestInit,
  fallbackMsg = 'Request failed',
): Promise<{ data: T; total: number | null }> {
  const res = await fetch(`${BASE_URL}${path}`, init);
  if (!res.ok) {
    throw new ApiError(res.status, `${fallbackMsg} with status ${res.status}`);
  }
  const rawTotal = res.headers?.get?.('x-total-count');
  const parsed = rawTotal !== null && rawTotal !== undefined ? Number(rawTotal) : NaN;
  const total = Number.isFinite(parsed) ? parsed : null;
  const data = (await res.json()) as T;
  return { data, total };
}

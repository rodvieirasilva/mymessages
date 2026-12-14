import { translate } from '../i18n';

// Configurable for deployments under a path prefix / separate API origin.
export const BASE_URL = import.meta.env.VITE_API_BASE_URL || '/v1';

export class ApiError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

const DEFAULT_TIMEOUT_MS = 30_000;

function withTimeoutSignal(init?: RequestInit): RequestInit | undefined {
  if (typeof AbortSignal === 'undefined' || typeof AbortSignal.timeout !== 'function') {
    return init;
  }
  const timeout = AbortSignal.timeout(DEFAULT_TIMEOUT_MS);
  const signal =
    init?.signal && typeof AbortSignal.any === 'function'
      ? AbortSignal.any([init.signal, timeout])
      : init?.signal ?? timeout;
  return { ...init, signal };
}

async function toApiError(res: Response, fallbackMsg: string): Promise<ApiError> {
  let detail = '';
  try {
    const contentType = res.headers?.get?.('content-type') ?? '';
    if (contentType.includes('json') && typeof res.json === 'function') {
      const body = (await res.json()) as { detail?: string; title?: string } | null;
      detail = body?.detail || body?.title || '';
    } else if (typeof res.text === 'function') {
      detail = (await res.text()).trim();
    }
  } catch {
    // Body already consumed or not readable - keep the fallback message.
  }
  return new ApiError(res.status, detail || `${fallbackMsg} with status ${res.status}`);
}

export async function fetchJson<T>(
  path: string,
  init?: RequestInit,
  fallbackMsg = translate('api.requestFailed'),
): Promise<T> {
  const res = await fetch(`${BASE_URL}${path}`, withTimeoutSignal(init));
  if (!res.ok) {
    throw await toApiError(res, fallbackMsg);
  }
  return res.json();
}

export async function fetchJsonWithTotal<T>(
  path: string,
  init?: RequestInit,
  fallbackMsg = translate('api.requestFailed'),
): Promise<{ data: T; total: number | null }> {
  const res = await fetch(`${BASE_URL}${path}`, withTimeoutSignal(init));
  if (!res.ok) {
    throw await toApiError(res, fallbackMsg);
  }
  const rawTotal = res.headers?.get?.('x-total-count');
  const parsed = rawTotal !== null && rawTotal !== undefined ? Number(rawTotal) : NaN;
  const total = Number.isFinite(parsed) ? parsed : null;
  const data = (await res.json()) as T;
  return { data, total };
}

import type { AccountSummary, AccountTreeNode } from '../types';
import { fetchJson } from './client';

export async function fetchAccounts(): Promise<AccountSummary[]> {
  return fetchJson<AccountSummary[]>('/accounts', undefined, 'Failed to fetch accounts');
}

export async function fetchAccountTree(): Promise<AccountTreeNode[]> {
  return fetchJson<AccountTreeNode[]>('/accounts/tree', undefined, 'Failed to fetch account tree');
}

export async function setAccountAlias(
  accountId: string,
  alias: string,
): Promise<{ account_id: string; alias: string | null }> {
  return fetchJson(
    `/accounts/${encodeURIComponent(accountId)}/alias`,
    {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ alias }),
    },
    'Failed to update account alias',
  );
}

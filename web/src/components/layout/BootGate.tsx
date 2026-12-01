import { useQuery } from '@tanstack/react-query';
import type { ReactNode } from 'react';
import { fetchAccounts, fetchAccountTree, fetchHealth } from '../../api';
import { queryKeys } from '../../api/queries';
import { SplashScreen } from './SplashScreen';

export function BootGate({ children }: { children: ReactNode }) {
  const healthQuery = useQuery({
    queryKey: queryKeys.health,
    queryFn: () => fetchHealth(),
    retry: 1,
    refetchInterval: (q) => (q.state.data?.status === 'loading' ? 1500 : false),
    staleTime: Infinity,
  });

  const serverReady = !healthQuery.isPending && healthQuery.data?.status !== 'loading';

  const accountsQuery = useQuery({
    queryKey: queryKeys.accounts,
    queryFn: () => fetchAccounts(),
    enabled: serverReady,
    staleTime: 60_000,
  });

  const accountTreeQuery = useQuery({
    queryKey: queryKeys.accountTree,
    queryFn: () => fetchAccountTree(),
    enabled: serverReady,
    staleTime: 60_000,
  });

  if (healthQuery.isPending || healthQuery.data?.status === 'loading') {
    return <SplashScreen health={healthQuery.data} />;
  }

  if (accountsQuery.isPending || accountTreeQuery.isPending) {
    return (
      <SplashScreen
        health={{
          status: 'loading',
          phase: 'loading_accounts',
          message: 'Loading accounts...',
        }}
      />
    );
  }

  return <>{children}</>;
}

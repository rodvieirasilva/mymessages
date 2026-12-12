import { useQuery, useQueryClient } from '@tanstack/react-query';
import type { ReactNode } from 'react';
import { fetchAccounts, fetchAccountTree, fetchBootstrap, fetchHealth } from '../../api';
import { queryKeys } from '../../api/queries';
import { SplashScreen } from './SplashScreen';
import { useI18n } from '../../i18n';

export function BootGate({ children }: { children: ReactNode }) {
  const { t } = useI18n();
  const queryClient = useQueryClient();
  const healthQuery = useQuery({
    queryKey: queryKeys.health,
    queryFn: () => fetchHealth(),
    retry: 1,
    refetchInterval: (q) => (q.state.data?.status === 'loading' ? 1500 : false),
    staleTime: Infinity,
  });

  const serverReady = !healthQuery.isPending && !healthQuery.isError && healthQuery.data?.status !== 'loading';

  const bootstrapQuery = useQuery({
    queryKey: queryKeys.bootstrap,
    queryFn: async () => {
      const boot = await fetchBootstrap();
      if (boot) {
        queryClient.setQueryData(queryKeys.accounts, boot.accounts);
        queryClient.setQueryData(queryKeys.accountTree, boot.tree);
        queryClient.setQueryData(queryKeys.ingestion, boot.ingestion);
        return boot;
      }
      const [accounts, tree] = await Promise.all([fetchAccounts(), fetchAccountTree()]);
      queryClient.setQueryData(queryKeys.accounts, accounts);
      queryClient.setQueryData(queryKeys.accountTree, tree);
      return { accounts, tree };
    },
    enabled: serverReady,
    staleTime: 60_000,
  });

  if (healthQuery.isError) {
    const msg =
      healthQuery.error instanceof Error
        ? healthQuery.error.message
        : t('boot.checkService');
    return <SplashScreen error={msg} onRetry={() => void healthQuery.refetch()} />;
  }

  if (healthQuery.isPending || healthQuery.data?.status === 'loading') {
    return <SplashScreen health={healthQuery.data} />;
  }

  if (bootstrapQuery.isError) {
    const msg =
      bootstrapQuery.error instanceof Error
        ? bootstrapQuery.error.message
        : t('boot.failedAccounts');
    return <SplashScreen error={msg} onRetry={() => void bootstrapQuery.refetch()} />;
  }

  if (bootstrapQuery.isPending) {
    return (
      <SplashScreen
        health={{
          status: 'loading',
          phase: 'loading_accounts',
          message: t('boot.loadingAccounts'),
        }}
      />
    );
  }

  return <>{children}</>;
}

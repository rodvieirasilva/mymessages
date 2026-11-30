import { useQuery } from '@tanstack/react-query';
import type { ReactNode } from 'react';
import { fetchHealth } from '../../api';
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

  if (healthQuery.data?.status === 'loading') {
    return <SplashScreen health={healthQuery.data} />;
  }

  return <>{children}</>;
}

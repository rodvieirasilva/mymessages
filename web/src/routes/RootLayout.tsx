import { useInfiniteQuery, useQuery, useQueryClient } from '@tanstack/react-query';
import { Outlet, useNavigate, useRouterState } from '@tanstack/react-router';
import { createContext, useCallback, useEffect, useState } from 'react';
import {
  type BootstrapResponse,
  fetchAccounts,
  fetchAccountTree,
  fetchChatsPage,
  fetchIngestionStatus,
} from '../api';
import { queryKeys } from '../api/queries';
import { ChatSidebar } from '../components/ChatSidebar';
import { FacetBar } from '../components/FacetBar';
import { AppHeader } from '../components/layout/AppHeader';
import { BootGate } from '../components/layout/BootGate';
import { NavDrawer } from '../components/layout/NavDrawer';
import { registerSpaNavigate } from '../components/ui/SpaLink';
import { ErrorBoundary } from '../components/ui/ErrorBoundary';
import { I18nProvider } from '../i18n';
import { useAccountScope } from '../hooks/useAccountScope';
import { useDebounce } from '../hooks/useDebounce';
import { useGlobalShortcuts } from '../hooks/useGlobalShortcuts';
import { initTheme, toggleTheme } from '../theme';
import type { ChatSummary, SearchFilters } from '../types';

export interface AppContextValue {
  filters: SearchFilters;
  updateFilters: (patch: Partial<SearchFilters>) => void;
  chats: ChatSummary[];
  chatsTotal: number | null;
  hasMoreChats: boolean;
  loadingMoreChats: boolean;
  loadMoreChats: () => void;
  chatsLoading: boolean;
  chatsError: boolean;
  refetchChats: () => void;
  chatFilter: string;
  setChatFilter: (v: string) => void;
  selectAccount: (acct: string | undefined) => void;
}

export const AppContext = createContext<AppContextValue>({
  filters: { query: '' },
  updateFilters: () => {},
  chats: [],
  chatsTotal: null,
  hasMoreChats: false,
  loadingMoreChats: false,
  loadMoreChats: () => {},
  chatsLoading: false,
  chatsError: false,
  refetchChats: () => {},
  chatFilter: '',
  setChatFilter: () => {},
  selectAccount: () => {},
});

function readInitialFilters(storedAccount?: string): SearchFilters {
  if (typeof window === 'undefined') return { query: '', account: storedAccount };
  const params = new URLSearchParams(window.location.search);
  const mediaType = params.get('media_type') || undefined;
  const hasMediaParam = params.get('has_media');
  const isFromMeParam = params.get('is_from_me');
  const urlAcct = params.get('account');
  return {
    query: params.get('q') || params.get('query') || '',
    source: params.get('source') || undefined,
    account: urlAcct !== null ? urlAcct || undefined : storedAccount,
    chat_id: params.get('chat_id') || undefined,
    sender_id: params.get('sender_id') || undefined,
    media_type: mediaType,
    has_media: hasMediaParam !== null ? hasMediaParam === 'true' : mediaType ? true : undefined,
    is_from_me: isFromMeParam !== null ? isFromMeParam === 'true' : undefined,
    from_date: params.get('from_date') || undefined,
    to_date: params.get('to_date') || undefined,
  };
}

function resolvePageTitle(pathname: string): string {
  if (pathname.startsWith('/dashboard')) return 'Dashboard';
  if (pathname.startsWith('/chats')) return 'Chats';
  if (pathname.startsWith('/people')) return 'People';
  if (pathname.startsWith('/search')) return 'Global Search';
  if (pathname.startsWith('/embeddings')) return 'Embeddings';
  return 'Messages';
}

function RootShell() {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const bootData = queryClient.getQueryData<BootstrapResponse>(queryKeys.bootstrap);
  const updateStatus = bootData?.update;
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const isMessagesHome = pathname === '/' || pathname === '/messages';
  const showChatSidebar = pathname === '/';
  const pageTitle = resolvePageTitle(pathname);

  useEffect(() => {
    if (typeof document !== 'undefined') {
      document.title = `${pageTitle} · mymessages`;
    }
  }, [pageTitle]);

  const [theme, setTheme] = useState<'dark' | 'light'>(() => initTheme());
  const [navOpen, setNavOpen] = useState(false);
  const [mobileSidebarOpen, setMobileSidebarOpen] = useState(false);

  const { account: storedAcct, setAccount: persistAccount } = useAccountScope();
  const [filters, setFilters] = useState<SearchFilters>(() => readInitialFilters(storedAcct));
  const [searchInput, setSearchInput] = useState(() => readInitialFilters(storedAcct).query);
  const [chatFilter, setChatFilter] = useState('');
  const debouncedChatFilter = useDebounce(chatFilter.trim(), 250);

  useEffect(() => {
    registerSpaNavigate((href) => {
      void navigate({ to: href as never });
    });
    return () => registerSpaNavigate(null);
  }, [navigate]);

  const closeMenus = useCallback(() => {
    setNavOpen(false);
    setMobileSidebarOpen(false);
  }, []);
  useGlobalShortcuts(closeMenus);

  const ingestionQuery = useQuery({
    queryKey: queryKeys.ingestion,
    queryFn: () => fetchIngestionStatus(),
    refetchInterval: (q) => (q.state.data?.active ? 5000 : 15_000),
  });
  const isSyncing = Boolean(ingestionQuery.data?.active);

  const accountsQuery = useQuery({
    queryKey: queryKeys.accounts,
    queryFn: () => fetchAccounts(),
    staleTime: 60_000,
    refetchInterval: isSyncing ? 5000 : false,
  });

  const accountTreeQuery = useQuery({
    queryKey: queryKeys.accountTree,
    queryFn: () => fetchAccountTree(),
    staleTime: 60_000,
    refetchInterval: isSyncing ? 5000 : false,
  });

  const CHATS_PAGE_SIZE = 50;
  const needsChats = showChatSidebar || pathname.startsWith('/chats');
  const effectiveChatQuery = debouncedChatFilter || (showChatSidebar ? filters.query.trim() : '') || undefined;
  const chatsQuery = useInfiniteQuery({
    queryKey: queryKeys.chats(filters, effectiveChatQuery),
    initialPageParam: 0,
    enabled: needsChats,
    staleTime: 30_000,
    queryFn: ({ pageParam, signal }) =>
      fetchChatsPage(
        filters.source,
        effectiveChatQuery,
        filters.account,
        {
          has_media: filters.has_media,
          media_type: filters.media_type,
          is_from_me: filters.is_from_me,
          limit: CHATS_PAGE_SIZE,
          offset: pageParam,
          include_last_message: false,
        },
        signal,
      ),
    getNextPageParam: (lastPage, allPages) => {
      const loaded = allPages.reduce((sum, p) => sum + p.items.length, 0);
      if (lastPage.total !== null) return loaded < lastPage.total ? loaded : undefined;
      return lastPage.items.length === CHATS_PAGE_SIZE ? loaded : undefined;
    },
    refetchInterval: isSyncing ? 5000 : false,
  });
  const chatPages = chatsQuery.data?.pages ?? [];
  const chatsList = chatPages.flatMap((p) => p.items);
  const chatsTotal = chatPages[0]?.total ?? null;

  const updateFilters = (patch: Partial<SearchFilters>) => {
    setFilters((prev) => ({ ...prev, ...patch }));
  };

  const selectAccount = (acct: string | undefined) => {
    persistAccount(acct);
    updateFilters({ account: acct, chat_id: undefined });
    void navigate({
      search: ((prev: Record<string, unknown>) => {
        const next = { ...prev };
        if (acct) next.account = acct;
        else delete next.account;
        delete next.chat_id;
        return next;
      }) as never,
      replace: true,
    });
  };

  const handleSearchSubmit = (queryOverride?: string) => {
    const q = (queryOverride ?? searchInput).trim();
    updateFilters({ query: q, chat_id: undefined });
    const search: Record<string, unknown> = {};
    if (q) search.q = q;
    if (filters.account) search.account = filters.account;
    if (filters.source) search.source = filters.source;
    if (filters.sender_id) search.sender_id = filters.sender_id;
    if (filters.media_type) search.media_type = filters.media_type;
    if (filters.has_media !== undefined) search.has_media = filters.has_media;
    if (filters.is_from_me !== undefined) search.is_from_me = filters.is_from_me;
    if (filters.from_date) search.from_date = filters.from_date;
    if (filters.to_date) search.to_date = filters.to_date;
    void navigate({ to: '/search', search: search as never });
  };

  return (
    <AppContext.Provider
      value={{
        filters,
        updateFilters,
        chats: chatsList,
        chatsTotal,
        hasMoreChats: Boolean(chatsQuery.hasNextPage),
        loadingMoreChats: chatsQuery.isFetchingNextPage,
        loadMoreChats: () => void chatsQuery.fetchNextPage(),
        chatsLoading: chatsQuery.isLoading,
        chatsError: chatsQuery.isError,
        refetchChats: () => void chatsQuery.refetch(),
        chatFilter,
        setChatFilter,
        selectAccount,
      }}
    >
      <div className="h-dvh flex flex-col overflow-hidden bg-slate-50 dark:bg-slate-950 text-slate-900 dark:text-slate-100">
        <AppHeader
          theme={theme}
          onToggleTheme={() => setTheme(toggleTheme())}
          navOpen={navOpen}
          onOpenNav={() => setNavOpen(true)}
          pageTitle={pageTitle}
          searchValue={searchInput}
          onSearchChange={setSearchInput}
          onSearchSubmit={() => handleSearchSubmit()}
          onPickExample={(query) => {
            setSearchInput(query);
            handleSearchSubmit(query);
          }}
          onSearchClear={() => {
            setSearchInput('');
            updateFilters({ query: '' });
          }}
          accounts={accountsQuery.data ?? []}
          accountTree={accountTreeQuery.data ?? []}
          selectedAccount={filters.account}
          onSelectAccount={selectAccount}
          ingestion={ingestionQuery.data}
          update={updateStatus}
        />

        <NavDrawer
          open={navOpen}
          onClose={() => setNavOpen(false)}
          account={filters.account}
          update={updateStatus}
        />

        <div className="flex-1 flex min-h-0 overflow-hidden">
          {showChatSidebar && (
            <ChatSidebar
              chats={chatsList}
              totalChats={chatsTotal}
              hasNextPage={Boolean(chatsQuery.hasNextPage)}
              isFetchingNextPage={chatsQuery.isFetchingNextPage}
              onLoadMore={() => void chatsQuery.fetchNextPage()}
              isLoading={chatsQuery.isLoading}
              isError={chatsQuery.isError}
              onRetry={() => void chatsQuery.refetch()}
              chatFilter={chatFilter}
              onChatFilterChange={setChatFilter}
              mobileOpen={mobileSidebarOpen}
              onCloseMobile={() => setMobileSidebarOpen(false)}
            />
          )}
          <main id="main-content" className="flex-1 flex flex-col min-w-0 min-h-0 overflow-hidden">
            {isMessagesHome && (
              <FacetBar
                filters={filters}
                accounts={accountsQuery.data ?? []}
                onChange={(patch) => {
                  updateFilters(patch);
                  if (patch.account !== undefined) persistAccount(patch.account);
                }}
              />
            )}
            <ErrorBoundary>
              <Outlet />
            </ErrorBoundary>
          </main>
        </div>
      </div>
    </AppContext.Provider>
  );
}

export function RootLayout() {
  return (
    <I18nProvider>
      <BootGate>
        <RootShell />
      </BootGate>
    </I18nProvider>
  );
}

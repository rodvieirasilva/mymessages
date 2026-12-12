import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  RouterProvider,
  createRootRoute,
  createRoute,
  createRouter,
  useNavigate,
  useParams,
} from '@tanstack/react-router';
import { useContext, useState } from 'react';
import { ChatsPage } from './routes/ChatsPage';
import { DashboardPage } from './routes/DashboardPage';
import { EmbeddingsPage } from './routes/EmbeddingsPage';
import { GlobalSearchPage, type SearchTab } from './routes/GlobalSearchPage';
import { MessagesPage } from './routes/MessagesPage';
import { PeoplePage } from './routes/PeoplePage';
import { AppContext, RootLayout } from './routes/RootLayout';

export const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      retry: 2,
      staleTime: 15_000,
      refetchOnWindowFocus: false,
    },
  },
});

function readChatQueryParams() {
  const s = typeof window !== 'undefined' ? new URLSearchParams(window.location.search) : null;
  const tsRaw = s?.get('ts');
  return {
    anchorTs: tsRaw && !Number.isNaN(Number(tsRaw)) ? Number(tsRaw) : undefined,
    highlightMsgId: s?.get('msg') ?? undefined,
  };
}

function IndexRouteComponent() {
  const { filters } = useContext(AppContext);
  return <MessagesPage filters={filters} />;
}

function DashboardRouteComponent() {
  const { filters, selectAccount } = useContext(AppContext);
  return <DashboardPage account={filters.account} onSelectAccount={selectAccount} />;
}

function ChatsIndexComponent() {
  const ctx = useContext(AppContext);
  return (
    <ChatsPage
      chats={ctx.chats}
      totalChats={ctx.chatsTotal}
      hasNextPage={ctx.hasMoreChats}
      isFetchingNextPage={ctx.loadingMoreChats}
      onLoadMore={ctx.loadMoreChats}
      isLoading={ctx.chatsLoading}
      isError={ctx.chatsError}
      onRetry={ctx.refetchChats}
      chatFilter={ctx.chatFilter}
      onChatFilterChange={ctx.setChatFilter}
      account={ctx.filters.account}
    />
  );
}

function ChatRouteComponent() {
  const { chatId } = useParams({ from: '/chats/$chatId' });
  const ctx = useContext(AppContext);
  const { anchorTs, highlightMsgId } = readChatQueryParams();
  return (
    <ChatsPage
      chats={ctx.chats}
      totalChats={ctx.chatsTotal}
      hasNextPage={ctx.hasMoreChats}
      isFetchingNextPage={ctx.loadingMoreChats}
      onLoadMore={ctx.loadMoreChats}
      isLoading={ctx.chatsLoading}
      isError={ctx.chatsError}
      onRetry={ctx.refetchChats}
      chatId={chatId}
      anchorTs={anchorTs}
      highlightMsgId={highlightMsgId}
      chatFilter={ctx.chatFilter}
      onChatFilterChange={ctx.setChatFilter}
      account={ctx.filters.account}
    />
  );
}

function PeopleRouteComponent() {
  const { filters } = useContext(AppContext);
  return <PeoplePage account={filters.account} />;
}

function PersonDetailComponent() {
  const { personId } = useParams({ from: '/people/$personId' });
  const { filters } = useContext(AppContext);
  return <PeoplePage initialPersonId={personId} account={filters.account} />;
}

function SearchRouteComponent() {
  const navigate = useNavigate();
  const { filters, updateFilters } = useContext(AppContext);
  const s = typeof window !== 'undefined' ? new URLSearchParams(window.location.search) : null;
  const initialTab = (s?.get('tab') as SearchTab) || 'all';
  const [tab, setTab] = useState<SearchTab>(initialTab);
  const mergedFilters = {
    ...filters,
    query: s?.get('q') ?? s?.get('query') ?? filters.query,
    chat_id: s?.get('chat_id') ?? filters.chat_id,
    sender_id: s?.get('sender_id') ?? filters.sender_id,
    source: s?.get('source') ?? filters.source,
    media_type: s?.get('media_type') ?? filters.media_type,
    from_date: s?.get('from_date') ?? filters.from_date,
    to_date: s?.get('to_date') ?? filters.to_date,
  };
  return (
    <GlobalSearchPage
      filters={mergedFilters}
      tab={tab}
      onTabChange={(next) => {
        setTab(next);
        void navigate({ search: ((prev: Record<string, unknown>) => ({ ...prev, tab: next })) as never });
      }}
      onFiltersChange={(patch) => {
        updateFilters(patch);
        void navigate({
          search: ((prev: Record<string, unknown>) => {
            const next: Record<string, unknown> = { ...prev, ...patch };
            if ('query' in patch) {
              next.q = patch.query || undefined;
              delete next.query;
            }
            return next;
          }) as never,
        });
      }}
    />
  );
}

function EmbeddingsRouteComponent() {
  const { filters } = useContext(AppContext);
  return <EmbeddingsPage account={filters.account} />;
}

const rootRoute = createRootRoute({ component: RootLayout });
const indexRoute = createRoute({ getParentRoute: () => rootRoute, path: '/', component: IndexRouteComponent });
const messagesRoute = createRoute({ getParentRoute: () => rootRoute, path: '/messages', component: IndexRouteComponent });
const chatsIndexRoute = createRoute({ getParentRoute: () => rootRoute, path: '/chats', component: ChatsIndexComponent });
const chatRoute = createRoute({ getParentRoute: () => rootRoute, path: '/chats/$chatId', component: ChatRouteComponent });
const dashboardRoute = createRoute({ getParentRoute: () => rootRoute, path: '/dashboard', component: DashboardRouteComponent });
const peopleRoute = createRoute({ getParentRoute: () => rootRoute, path: '/people', component: PeopleRouteComponent });
const personDetailRoute = createRoute({ getParentRoute: () => rootRoute, path: '/people/$personId', component: PersonDetailComponent });
const searchRoute = createRoute({ getParentRoute: () => rootRoute, path: '/search', component: SearchRouteComponent });
const embeddingsRoute = createRoute({ getParentRoute: () => rootRoute, path: '/embeddings', component: EmbeddingsRouteComponent });

const routeTree = rootRoute.addChildren([
  indexRoute,
  messagesRoute,
  chatsIndexRoute,
  chatRoute,
  dashboardRoute,
  peopleRoute,
  personDetailRoute,
  searchRoute,
  embeddingsRoute,
]);
export const router = createRouter({ routeTree });

export function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>
  );
}

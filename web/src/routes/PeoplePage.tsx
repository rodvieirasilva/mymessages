import { useInfiniteQuery, useQuery } from '@tanstack/react-query';
import { Users } from 'lucide-react';
import { useState } from 'react';
import {
  fetchPeoplePage,
  fetchPersonChats,
  fetchPersonProfile,
  type PeopleSort,
} from '../api';
import { queryKeys } from '../api/queries';
import { PageHeader } from '../components/layout/PageHeader';
import { PeopleList } from '../components/people/PeopleList';
import { PersonProfileCard } from '../components/people/PersonProfileCard';
import { EmptyState, ErrorState, LoadingSpinner } from '../components/ui/States';
import { useDebounce } from '../hooks/useDebounce';
import { useI18n } from '../i18n';

const PEOPLE_PAGE_SIZE = 50;

export interface PeoplePageProps {
  initialPersonId?: string;
  account?: string;
}

export function PeoplePage({ initialPersonId, account }: PeoplePageProps) {
  const { t } = useI18n();
  const urlId =
    initialPersonId ??
    (typeof window !== 'undefined' ? new URLSearchParams(window.location.search).get('id') : null);
  const [selectedId, setSelectedId] = useState<string | null>(urlId);
  const [filter, setFilter] = useState('');
  const [sort, setSort] = useState<PeopleSort>('messages');
  const debouncedFilter = useDebounce(filter.trim(), 250);

  const peopleQuery = useInfiniteQuery({
    queryKey: queryKeys.people(account, debouncedFilter, sort),
    initialPageParam: 0,
    queryFn: ({ pageParam, signal }) =>
      fetchPeoplePage({
        account,
        query: debouncedFilter || undefined,
        sort,
        limit: PEOPLE_PAGE_SIZE,
        offset: pageParam,
        signal,
      }),
    getNextPageParam: (lastPage, allPages) => {
      const loaded = allPages.reduce((sum, p) => sum + p.items.length, 0);
      if (lastPage.total !== null) {
        return loaded < lastPage.total ? loaded : undefined;
      }
      return lastPage.items.length === PEOPLE_PAGE_SIZE ? loaded : undefined;
    },
  });

  const personProfileQuery = useQuery({
    queryKey: queryKeys.personProfile(selectedId ?? undefined, account),
    queryFn: ({ signal }) => fetchPersonProfile(selectedId!, { account, include_chats: true, signal }),
    enabled: Boolean(selectedId),
  });

  const personChatsQuery = useQuery({
    queryKey: queryKeys.personChats(selectedId ?? undefined, account),
    queryFn: () => fetchPersonChats(selectedId!, { account }),
    enabled: Boolean(selectedId) && Boolean(personProfileQuery.data) && personProfileQuery.data?.chats === undefined,
  });

  const personChats = personProfileQuery.data?.chats ?? personChatsQuery.data ?? [];
  const personChatsLoading = personProfileQuery.isLoading || (personProfileQuery.data?.chats === undefined && personChatsQuery.isLoading);

  const pages = peopleQuery.data?.pages ?? [];
  const people = pages.flatMap((p) => p.items);
  const total = pages[0]?.total ?? null;
  const selectedPerson =
    people.find((p) => p.id === selectedId) ?? personProfileQuery.data ?? null;

  return (
    <div data-testid="people-page" className="ui-page">
      <PageHeader
        icon={<Users className="h-4 w-4" />}
        title={t('people.title')}
        badge={total != null ? total.toLocaleString() : people.length > 0 ? people.length : null}
        subtitle={t('people.subtitle')}
        actions={
          <div className="flex items-center gap-2">
            <input
              type="text"
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              data-testid="people-search-input"
              aria-label={t('people.filterAria')}
              placeholder={t('people.filterPlaceholder')}
              className="ui-input w-44 sm:w-56 min-h-[38px]"
            />
            <select
              value={sort}
              onChange={(e) => setSort(e.target.value as PeopleSort)}
              data-testid="people-sort"
              aria-label={t('people.sortAria')}
              className="ui-input w-auto shrink-0 min-h-[38px]"
            >
              <option value="messages">{t('people.sort.messages')}</option>
              <option value="chats">{t('people.sort.chats')}</option>
              <option value="name">{t('people.sort.name')}</option>
            </select>
          </div>
        }
      />
      <div className="flex-1 min-h-0 flex flex-col overflow-hidden p-3 sm:p-6">
        <div className="max-w-5xl w-full mx-auto flex-1 min-h-0 flex flex-col gap-4">

        {peopleQuery.isLoading ? (
          <LoadingSpinner label={t('people.loading')} />
        ) : peopleQuery.isError ? (
          <ErrorState
            testId="people-error-state"
            message={
              peopleQuery.error instanceof Error
                ? peopleQuery.error.message
                : t('people.failed')
            }
            onRetry={() => void peopleQuery.refetch()}
          />
        ) : (
          <div className="flex-1 min-h-0 grid grid-cols-1 lg:grid-cols-2 gap-4 sm:gap-6">
            <PeopleList
              people={people}
              total={total}
              selectedId={selectedId}
              hasNextPage={Boolean(peopleQuery.hasNextPage)}
              isFetchingNextPage={peopleQuery.isFetchingNextPage}
              onSelect={setSelectedId}
              onLoadMore={() => void peopleQuery.fetchNextPage()}
            />

            <div
              className={`ui-card overflow-hidden flex-col min-h-0 ${
                selectedId ? 'flex' : 'hidden lg:flex'
              }`}
            >
              {!selectedPerson ? (
                <EmptyState
                  title={t('people.select.title')}
                  subtitle={t('people.select.subtitle')}
                />
              ) : (
                <PersonProfileCard
                  person={selectedPerson}
                  profile={personProfileQuery.data}
                  chats={personChats}
                  chatsLoading={personChatsLoading}
                  account={account}
                  onBack={() => setSelectedId(null)}
                />
              )}
            </div>
          </div>
        )}
        </div>
      </div>
    </div>
  );
}

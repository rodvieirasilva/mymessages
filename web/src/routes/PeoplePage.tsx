import { useQuery } from '@tanstack/react-query';
import { Users } from 'lucide-react';
import { useState } from 'react';
import { fetchPeople, fetchPersonChats, fetchPersonProfile } from '../api';
import { queryKeys } from '../api/queries';
import { PersonProfileCard } from '../components/people/PersonProfileCard';
import { EmptyState, LoadingSpinner } from '../components/ui/States';
import { useDebounce } from '../hooks/useDebounce';

export interface PeoplePageProps {
  initialPersonId?: string;
  account?: string;
}

export function PeoplePage({ initialPersonId, account }: PeoplePageProps) {
  const urlId =
    initialPersonId ??
    (typeof window !== 'undefined' ? new URLSearchParams(window.location.search).get('id') : null);
  const [selectedId, setSelectedId] = useState<string | null>(urlId);
  const [filter, setFilter] = useState('');
  const debouncedFilter = useDebounce(filter.trim(), 250);

  const peopleQuery = useQuery({
    queryKey: queryKeys.people(account, debouncedFilter),
    queryFn: () => fetchPeople({ account, query: debouncedFilter || undefined, limit: 100 }),
  });

  const personProfileQuery = useQuery({
    queryKey: queryKeys.personProfile(selectedId ?? undefined, account),
    queryFn: () => fetchPersonProfile(selectedId!, { account }),
    enabled: Boolean(selectedId),
  });

  const personChatsQuery = useQuery({
    queryKey: queryKeys.personChats(selectedId ?? undefined, account),
    queryFn: () => fetchPersonChats(selectedId!, { account }),
    enabled: Boolean(selectedId),
  });

  const people = peopleQuery.data ?? [];
  const selectedPerson =
    people.find((p) => p.id === selectedId) ?? personProfileQuery.data ?? null;

  return (
    <div
      data-testid="people-page"
      className="flex-1 min-h-0 flex flex-col overflow-hidden bg-slate-50 dark:bg-slate-950 p-3 sm:p-6"
    >
      <div className="max-w-5xl w-full mx-auto flex-1 min-h-0 flex flex-col gap-4">
        <div className="shrink-0 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
          <div className="flex items-center gap-2.5">
            <Users className="h-5 w-5 text-indigo-500" />
            <h1 className="text-lg font-bold text-slate-900 dark:text-white">People</h1>
          </div>
          <input
            type="text"
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            data-testid="people-search-input"
            placeholder="Filter by name or phone..."
            className="ui-input sm:max-w-xs min-h-[40px]"
          />
        </div>

        {peopleQuery.isLoading ? (
          <LoadingSpinner label="Loading people..." />
        ) : (
          <div className="flex-1 min-h-0 grid grid-cols-1 lg:grid-cols-2 gap-4 sm:gap-6">
            <div
              className={`ui-card overflow-hidden flex-col min-h-0 ${
                selectedId ? 'hidden lg:flex' : 'flex'
              }`}
            >
              <div className="ui-card-header">Contacts ({people.length})</div>
              <div
                data-testid="people-list"
                className="divide-y divide-slate-100 dark:divide-slate-800/80 flex-1 min-h-0 overflow-y-auto custom-scroll"
              >
                {people.map((p) => (
                  <button
                    key={p.id}
                    type="button"
                    data-testid={`person-item-${p.id}`}
                    onClick={() => setSelectedId(p.id)}
                    className={`w-full text-left px-4 py-3 min-h-[48px] flex items-center justify-between transition-colors ${
                      selectedId === p.id
                        ? 'bg-indigo-50 dark:bg-indigo-950/40'
                        : 'hover:bg-slate-50 dark:hover:bg-slate-800/40'
                    }`}
                  >
                    <div className="min-w-0 pr-3">
                      <div className="text-sm font-medium text-slate-900 dark:text-slate-100 truncate">
                        {p.display_name || p.remote_id}
                      </div>
                      {p.display_name && p.display_name !== p.remote_id && (
                        <div className="text-xs text-slate-500 dark:text-slate-400 truncate">
                          {p.remote_id}
                        </div>
                      )}
                    </div>
                    <div className="text-right shrink-0">
                      <div className="text-xs font-semibold text-indigo-600 dark:text-indigo-400">
                        {p.total_messages.toLocaleString()} msgs
                      </div>
                      <div className="text-[11px] text-slate-500 dark:text-slate-400">
                        {p.chat_count} {p.chat_count === 1 ? 'chat' : 'chats'}
                      </div>
                    </div>
                  </button>
                ))}
              </div>
            </div>

            <div
              className={`ui-card overflow-hidden flex-col min-h-0 ${
                selectedId ? 'flex' : 'hidden lg:flex'
              }`}
            >
              {!selectedPerson ? (
                <EmptyState
                  title="Select a person"
                  subtitle="Click any contact on the left to see their summary, chats, and message counts."
                />
              ) : (
                <PersonProfileCard
                  person={selectedPerson}
                  profile={personProfileQuery.data}
                  chats={personChatsQuery.data ?? []}
                  chatsLoading={personChatsQuery.isLoading}
                  account={account}
                  onBack={() => setSelectedId(null)}
                />
              )}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

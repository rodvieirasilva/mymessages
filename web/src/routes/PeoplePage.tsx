import { useQuery } from '@tanstack/react-query';
import { Loader2, MessageSquare, Users } from 'lucide-react';
import { useState } from 'react';
import { fetchPeople, fetchPersonChats } from '../api';
import { formatDate } from '../lib/format';

export function PeoplePage() {
  const initialId =
    typeof window !== 'undefined' ? new URLSearchParams(window.location.search).get('id') : null;
  const [selectedId, setSelectedId] = useState<string | null>(initialId);
  const [filter, setFilter] = useState('');

  const peopleQuery = useQuery({
    queryKey: ['people'],
    queryFn: () => fetchPeople(),
  });

  const personChatsQuery = useQuery({
    queryKey: ['person-chats', selectedId],
    queryFn: () => fetchPersonChats(selectedId!),
    enabled: Boolean(selectedId),
  });

  const people = (peopleQuery.data ?? []).filter((p) => {
    if (!filter.trim()) return true;
    const q = filter.toLowerCase();
    return (
      (p.display_name ?? '').toLowerCase().includes(q) ||
      p.remote_id.toLowerCase().includes(q)
    );
  });

  const selectedPerson = peopleQuery.data?.find((p) => p.id === selectedId);

  return (
    <div className="flex-1 min-h-0 overflow-y-auto custom-scroll p-4 sm:p-6 bg-slate-50 dark:bg-slate-950">
      <div className="max-w-5xl mx-auto space-y-6">
        <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
          <div className="flex items-center gap-2.5">
            <Users className="h-5 w-5 text-indigo-500" />
            <h1 className="text-lg font-bold text-slate-900 dark:text-white">People</h1>
          </div>
          <input
            type="text"
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            placeholder="Filter by name or phone..."
            className="rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 px-3 py-1.5 text-sm text-slate-900 dark:text-slate-100 focus:outline-none focus:ring-2 focus:ring-indigo-500"
          />
        </div>

        {peopleQuery.isLoading ? (
          <div className="flex items-center justify-center py-12 text-sm text-slate-500">
            <Loader2 className="h-5 w-5 animate-spin mr-2 text-indigo-500" /> Loading people...
          </div>
        ) : (
          <div className="grid grid-cols-1 lg:grid-cols-2 gap-6">
            <div className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-hidden shadow-sm">
              <div className="px-4 py-3 border-b border-slate-200 dark:border-slate-800 text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                Contacts ({people.length})
              </div>
              <div className="divide-y divide-slate-100 dark:divide-slate-800/80 max-h-[65vh] overflow-y-auto custom-scroll">
                {people.map((p) => (
                  <button
                    key={p.id}
                    type="button"
                    onClick={() => setSelectedId(p.id)}
                    className={`w-full text-left px-4 py-3 flex items-center justify-between transition-colors ${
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

            <div className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-hidden shadow-sm">
              <div className="px-4 py-3 border-b border-slate-200 dark:border-slate-800 text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                {selectedPerson
                  ? `Chats for ${selectedPerson.display_name || selectedPerson.remote_id}`
                  : 'Select a person to view their chats'}
              </div>
              {!selectedId ? (
                <div className="p-8 text-center text-sm text-slate-500 dark:text-slate-400">
                  Click any contact on the left to see all chats they belong to and their message counts.
                </div>
              ) : personChatsQuery.isLoading ? (
                <div className="p-8 flex items-center justify-center text-sm text-slate-500">
                  <Loader2 className="h-4 w-4 animate-spin mr-2 text-indigo-500" /> Loading chats...
                </div>
              ) : (
                <div className="divide-y divide-slate-100 dark:divide-slate-800/80 max-h-[65vh] overflow-y-auto custom-scroll">
                  {(personChatsQuery.data ?? []).map((c) => (
                    <a
                      key={c.chat_id}
                      href={`/chats/${encodeURIComponent(c.chat_id)}`}
                      className="flex items-center justify-between px-4 py-3 hover:bg-slate-50 dark:hover:bg-slate-800/40 transition-colors"
                    >
                      <div className="min-w-0 pr-3">
                        <div className="text-sm font-medium text-slate-900 dark:text-slate-100 truncate flex items-center gap-1.5">
                          <MessageSquare className="h-3.5 w-3.5 text-slate-400 shrink-0" />
                          <span className="truncate">{c.chat_name || c.chat_id}</span>
                        </div>
                        <div className="text-xs text-slate-500 dark:text-slate-400">
                          {c.source} · {formatDate(c.last_message_at)}
                        </div>
                      </div>
                      <div className="text-xs font-semibold text-indigo-600 dark:text-indigo-400 whitespace-nowrap">
                        {c.message_count.toLocaleString()} msgs
                      </div>
                    </a>
                  ))}
                </div>
              )}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

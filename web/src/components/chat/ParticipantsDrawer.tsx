import type { ChatParticipant } from '../../api';
import { SpaLink } from '../ui/SpaLink';

export function ParticipantsDrawer({
  participants,
  open,
}: {
  participants: ChatParticipant[];
  open: boolean;
}) {
  if (!open || participants.length === 0) return null;

  return (
    <div
      data-testid="chat-participants-panel"
      className="shrink-0 border-b border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900/80 px-4 py-2.5 max-h-48 overflow-y-auto custom-scroll"
    >
      <div className="flex flex-wrap gap-2">
        {participants.map((p) => (
          <SpaLink
            key={p.id}
            href={`/people/${encodeURIComponent(p.id)}`}
            data-testid={`participant-link-${p.id}`}
            className="inline-flex items-center gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2.5 py-1.5 min-h-[34px] text-xs hover:border-indigo-500 transition-colors"
          >
            <span className="font-medium text-slate-900 dark:text-slate-100">
              {p.display_name || p.remote_id}
            </span>
            {p.display_name && p.display_name !== p.remote_id && (
              <span className="text-slate-400 dark:text-slate-500">{p.remote_id}</span>
            )}
            <span className="font-semibold text-indigo-600 dark:text-indigo-400">
              {p.message_count.toLocaleString()}
            </span>
          </SpaLink>
        ))}
      </div>
    </div>
  );
}

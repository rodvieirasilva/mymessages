import type { ChatInfoParticipant } from '../../../api';
import { CHART_PALETTE, DonutChart, type DonutSlice } from '../../charts/DonutChart';
import { SpaLink } from '../../ui/SpaLink';
import { useI18n } from '../../../i18n';

export function ChatInfoParticipants({
  participants,
}: {
  participants: ChatInfoParticipant[];
}) {
  const { t } = useI18n();
  if (participants.length === 0) {
    return (
      <p className="text-xs text-slate-500 dark:text-slate-400 py-4 text-center">
        {t('chatInfo.noParticipantMessages')}
      </p>
    );
  }

  const MAX_SLICES = 7;
  const top = participants.slice(0, MAX_SLICES);
  const rest = participants.slice(MAX_SLICES);
  const slices: DonutSlice[] = top.map((p) => ({
    id: p.id,
    label: p.display_name || p.remote_id,
    value: p.message_count,
    href: `/people/${encodeURIComponent(p.id)}`,
  }));
  if (rest.length > 0) {
    slices.push({
      id: '__others__',
      label: t('chatInfo.others', { count: rest.length }),
      value: rest.reduce((s, p) => s + p.message_count, 0),
    });
  }

  const maxCount = Math.max(1, participants[0]?.message_count ?? 1);

  return (
    <div data-testid="chat-info-participants" className="space-y-5">
      <DonutChart
        title={t('chatInfo.messageShare')}
        slices={slices}
        testId="chat-participants-pie"
        centerLabel={t('common.messages')}
      />

      <div className="space-y-2">
        <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
          {t('chatInfo.leaderboard', { count: participants.length })}
        </h3>
        <div className="space-y-2">
          {participants.map((p, idx) => {
            const widthPct = Math.max(4, Math.round((p.message_count / maxCount) * 100));
            return (
              <SpaLink
                key={p.id}
                href={`/people/${encodeURIComponent(p.id)}`}
                data-testid={`chat-info-participant-${p.id}`}
                className="block rounded-lg border border-slate-200/80 dark:border-slate-800 bg-white dark:bg-slate-900/50 p-2.5 hover:border-blue-500 transition-colors"
              >
                <div className="flex items-center justify-between gap-2 text-xs mb-1">
                  <span className="font-medium text-slate-900 dark:text-slate-100 truncate">
                    {idx + 1}. {p.display_name || p.remote_id}
                  </span>
                  <span className="font-mono text-[11px] text-slate-500 dark:text-slate-400 shrink-0 tabular-nums">
                    {p.message_count.toLocaleString()} ({p.percentage}%)
                  </span>
                </div>
                <div className="h-1.5 w-full rounded-full bg-slate-100 dark:bg-slate-800 overflow-hidden">
                  <div
                    className="h-full rounded-full"
                    style={{
                      width: `${widthPct}%`,
                      backgroundColor: CHART_PALETTE[idx % CHART_PALETTE.length],
                    }}
                  />
                </div>
              </SpaLink>
            );
          })}
        </div>
      </div>
    </div>
  );
}

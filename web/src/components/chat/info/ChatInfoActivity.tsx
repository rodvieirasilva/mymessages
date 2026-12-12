import type { ChatInfo } from '../../../api';
import { DonutChart } from '../../charts/DonutChart';
import { useI18n } from '../../../i18n';

const WEEKDAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];

export function ChatInfoActivity({ info }: { info: ChatInfo }) {
  const { t } = useI18n();
  const maxHour = Math.max(1, ...info.by_hour.map((h) => h.count));
  const maxWeekday = Math.max(1, ...info.by_weekday.map((w) => w.count));
  const maxMonth = Math.max(1, ...info.monthly_activity.map((m) => m.total));

  return (
    <div data-testid="chat-info-activity" className="space-y-5">
      <div>
        <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400 mb-2">
          By Hour of Day (UTC)
        </h3>
        <div className="flex items-end gap-0.5 h-20 pt-2">
          {info.by_hour.map((b) => {
            const pct = b.count > 0 ? Math.max(6, Math.round((b.count / maxHour) * 100)) : 2;
            return (
              <div
                key={b.hour}
                title={`${String(b.hour).padStart(2, '0')}:00 — ${b.count.toLocaleString()} msgs`}
                className="flex-1 flex flex-col items-center justify-end h-full"
              >
                <div
                  className={`w-full rounded-t ${
                    b.count > 0 ? 'bg-blue-500 dark:bg-blue-400' : 'bg-slate-200 dark:bg-slate-800'
                  }`}
                  style={{ height: `${pct}%` }}
                />
              </div>
            );
          })}
        </div>
        <div className="flex justify-between text-[10px] text-slate-400 mt-1 font-mono">
          <span>00h</span>
          <span>06h</span>
          <span>12h</span>
          <span>18h</span>
          <span>23h</span>
        </div>
      </div>

      <div>
        <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400 mb-2">
          By Day of Week
        </h3>
        <div className="grid grid-cols-7 gap-1.5 items-end h-24 pt-2">
          {info.by_weekday.map((b) => {
            const pct = b.count > 0 ? Math.max(8, Math.round((b.count / maxWeekday) * 100)) : 3;
            return (
              <div
                key={b.weekday}
                title={`${WEEKDAYS[b.weekday] ?? b.weekday}: ${b.count.toLocaleString()} msgs`}
                className="flex flex-col items-center justify-end h-full gap-1"
              >
                <div className="w-full flex-1 flex items-end">
                  <div
                    className={`w-full rounded-t ${
                      b.count > 0 ? 'bg-indigo-500 dark:bg-indigo-400' : 'bg-slate-200 dark:bg-slate-800'
                    }`}
                    style={{ height: `${pct}%` }}
                  />
                </div>
                <span className="text-[10px] text-slate-500 dark:text-slate-400">
                  {WEEKDAYS[b.weekday] ?? b.weekday}
                </span>
              </div>
            );
          })}
        </div>
      </div>

      {info.monthly_activity.length > 0 && (
        <div>
          <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400 mb-2">
            Monthly Volume ({info.monthly_activity.length} mos)
          </h3>
          <div className="flex items-end gap-1 h-24 pt-2">
            {info.monthly_activity.slice(-12).map((m) => {
              const totalPct = Math.max(6, Math.round((m.total / maxMonth) * 100));
              const sentPct = m.total > 0 ? Math.round((m.sent / m.total) * 100) : 0;
              return (
                <div
                  key={m.month}
                  title={`${m.month}: ${m.total.toLocaleString()} (${m.sent} sent / ${m.received} recv)`}
                  className="flex-1 flex flex-col items-center justify-end h-full gap-1 min-w-0"
                >
                  <div className="w-full flex-1 flex items-end">
                    <div
                      className="w-full rounded-t overflow-hidden flex flex-col justify-end bg-emerald-500"
                      style={{ height: `${totalPct}%` }}
                    >
                      <div className="w-full bg-blue-500" style={{ height: `${sentPct}%` }} />
                    </div>
                  </div>
                  <span className="text-[9px] text-slate-400 truncate w-full text-center">
                    {m.month.slice(5)}
                  </span>
                </div>
              );
            })}
          </div>
          <div className="flex items-center gap-3 text-[10px] text-slate-500 dark:text-slate-400 mt-1.5">
            <span className="flex items-center gap-1">
              <span className="w-2 h-2 rounded-sm bg-blue-500" /> Sent
            </span>
            <span className="flex items-center gap-1">
              <span className="w-2 h-2 rounded-sm bg-emerald-500" /> Received
            </span>
          </div>
        </div>
      )}

      {info.media_types.length > 0 && (
        <DonutChart
          title={t('chatInfo.mediaTypes')}
          slices={info.media_types.map((mt) => ({
            id: mt.media_type,
            label: mt.media_type,
            value: mt.count,
          }))}
          testId="chat-media-pie"
          centerLabel="files"
        />
      )}
    </div>
  );
}

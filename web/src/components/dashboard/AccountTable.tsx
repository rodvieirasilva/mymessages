import type { VaultStats } from '../../api';

export function AccountTable({
  accounts,
  onSelectAccount,
}: {
  accounts: NonNullable<VaultStats['accounts']>;
  onSelectAccount?: (accountId: string) => void;
}) {
  if (accounts.length === 0) return null;

  return (
    <div className="ui-card overflow-hidden">
      <div className="px-5 py-3.5 border-b border-slate-200 dark:border-slate-800">
        <h2 className="text-sm font-semibold text-slate-800 dark:text-slate-200">
          By Account &amp; Source
        </h2>
      </div>
      <div className="custom-scroll sm:overflow-x-auto">
        <table className="w-full text-left text-sm">
          <thead className="bg-slate-50 dark:bg-slate-800/50 text-xs uppercase text-slate-500 dark:text-slate-400">
            <tr>
              <th className="px-4 sm:px-5 py-2.5 font-medium">Account</th>
              <th className="hidden sm:table-cell px-4 py-2.5 font-medium">Source</th>
              <th className="hidden sm:table-cell px-4 py-2.5 font-medium text-right">Chats</th>
              <th className="hidden md:table-cell px-4 py-2.5 font-medium text-right">Sent</th>
              <th className="hidden md:table-cell px-4 py-2.5 font-medium text-right">Received</th>
              <th className="px-4 sm:px-5 py-2.5 font-medium text-right">Total</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-slate-100 dark:divide-slate-800/80">
            {accounts.map((a) => {
              const label = a.account_alias || a.account;
              return (
                <tr
                  key={`${a.account}:${a.source}`}
                  role={onSelectAccount ? 'button' : undefined}
                  tabIndex={onSelectAccount ? 0 : undefined}
                  onClick={() => onSelectAccount?.(a.account)}
                  onKeyDown={(e) => {
                    if (onSelectAccount && (e.key === 'Enter' || e.key === ' ')) {
                      e.preventDefault();
                      onSelectAccount(a.account);
                    }
                  }}
                  className={
                    onSelectAccount
                      ? 'cursor-pointer hover:bg-slate-50 dark:hover:bg-slate-800/40 active:bg-slate-100 dark:active:bg-slate-800/70 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-blue-500'
                      : 'hover:bg-slate-50 dark:hover:bg-slate-800/40'
                  }
                >
                  <td className="px-4 sm:px-5 py-2.5 font-medium text-slate-900 dark:text-slate-100">
                    <div>{label}</div>
                    {a.account_alias && a.account_alias !== a.account && (
                      <div className="text-[11px] text-slate-400">{a.account}</div>
                    )}
                  </td>
                  <td className="hidden sm:table-cell px-4 py-2.5 text-slate-600 dark:text-slate-300 capitalize">
                    {a.source}
                  </td>
                  <td className="hidden sm:table-cell px-4 py-2.5 text-right tabular-nums text-slate-700 dark:text-slate-300">
                    {a.chat_count.toLocaleString()}
                  </td>
                  <td className="hidden md:table-cell px-4 py-2.5 text-right tabular-nums text-indigo-600 dark:text-indigo-400">
                    {a.sent_count.toLocaleString()}
                  </td>
                  <td className="hidden md:table-cell px-4 py-2.5 text-right tabular-nums text-emerald-600 dark:text-emerald-400">
                    {a.received_count.toLocaleString()}
                  </td>
                  <td className="px-4 sm:px-5 py-2.5 text-right tabular-nums font-semibold text-slate-900 dark:text-slate-100">
                    {a.total_count.toLocaleString()}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </div>
  );
}

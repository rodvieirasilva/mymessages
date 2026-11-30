import type { ReactNode } from 'react';

export function Badge({
  children,
  tone = 'blue',
  testId,
}: {
  children: ReactNode;
  tone?: 'blue' | 'slate' | 'indigo' | 'emerald';
  testId?: string;
}) {
  const tones = {
    blue: 'bg-blue-500/15 text-blue-600 dark:text-blue-300',
    indigo: 'bg-indigo-500/15 text-indigo-600 dark:text-indigo-300',
    emerald: 'bg-emerald-500/15 text-emerald-600 dark:text-emerald-300',
    slate: 'bg-slate-200 dark:bg-slate-800 text-slate-700 dark:text-slate-300',
  };
  return (
    <span
      data-testid={testId}
      className={`shrink-0 rounded px-1.5 py-0.5 text-[10px] font-bold uppercase ${tones[tone]}`}
    >
      {children}
    </span>
  );
}

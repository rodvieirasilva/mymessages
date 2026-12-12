import { CircleHelp, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';

export interface SearchExamplesProps {
  /** Fill (and usually submit) the search box with the picked query. */
  onPick: (query: string) => void;
  className?: string;
}

interface Example {
  query: string;
  label: string;
}

interface ExampleGroup {
  title: string;
  hint?: string;
  examples: Example[];
}

export const QUERY_EXAMPLE_GROUPS: ExampleGroup[] = [
  {
    title: 'Dates',
    hint: 'after:/before: accept YYYY-MM-DD (or a unix timestamp). Combine both for a range.',
    examples: [
      { query: 'after:2026-01-01', label: 'since Jan 1, 2026' },
      { query: 'before:2026-06-30', label: 'before Jun 30, 2026' },
      { query: 'after:2026-11-01 before:2026-12-01', label: 'November 2026' },
      { query: 'after:2026-12-01 invoice', label: 'text + date together' },
    ],
  },
  {
    title: 'People & chats',
    examples: [
      { query: 'from:Carolina', label: 'from one person' },
      { query: 'chat:5511999999999@s.whatsapp.net', label: 'one chat (JID or id)' },
    ],
  },
  {
    title: 'Media & direction',
    examples: [
      { query: 'type:image', label: 'images only' },
      { query: 'has:media', label: 'anything with an attachment' },
      { query: 'type:document invoice', label: 'documents mentioning invoice' },
      { query: 'is:outgoing', label: 'sent by you' },
      { query: 'is:incoming', label: 'received' },
    ],
  },
  {
    title: 'Source & account',
    examples: [
      { query: 'source:telegram', label: 'Telegram only' },
      { query: 'account:phone_a', label: 'one account' },
    ],
  },
];

export function SearchExamples({ onPick, className = '' }: SearchExamplesProps) {
  const [open, setOpen] = useState(false);
  const dialogRef = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    // jsdom implements <dialog> only partially; keep a manual fallback.
    if (open && !dialog.hasAttribute('open')) {
      if (typeof dialog.showModal === 'function') dialog.showModal();
      dialog.setAttribute('open', '');
    } else if (!open && dialog.hasAttribute('open')) {
      if (typeof dialog.close === 'function') dialog.close();
      dialog.removeAttribute('open');
    }
  }, [open]);

  const pick = (query: string) => {
    onPick(query);
    setOpen(false);
  };

  return (
    <>
      <button
        type="button"
        data-testid="query-examples-button"
        aria-haspopup="dialog"
        aria-expanded={open}
        title="Query examples"
        onClick={() => setOpen(true)}
        className={`ui-btn-ghost p-2 min-h-[40px] min-w-[40px] ${className}`}
      >
        <CircleHelp className="h-4 w-4" />
        <span className="sr-only">Query examples</span>
      </button>

      <dialog
        ref={dialogRef}
        data-testid="query-examples-dialog"
        aria-labelledby="query-examples-title"
        onClose={() => setOpen(false)}
        onClick={(e) => {
          if (e.target === dialogRef.current) setOpen(false);
        }}
        onKeyDown={(e) => {
          if (e.key === 'Escape') setOpen(false);
        }}
        className="w-[min(94vw,680px)] max-h-[82vh] overflow-y-auto rounded-xl border border-slate-200 bg-white p-0 text-slate-900 shadow-2xl backdrop:bg-black/50 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
      >
        <div className="sticky top-0 flex items-center justify-between gap-3 border-b border-slate-200 bg-white px-4 py-3 dark:border-slate-800 dark:bg-slate-900">
          <h2 id="query-examples-title" className="text-sm font-semibold">
            Query examples
          </h2>
          <button
            type="button"
            data-testid="query-examples-close"
            aria-label="Close query examples"
            onClick={() => setOpen(false)}
            className="rounded-md p-1 text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="space-y-4 px-4 py-3">
          <p className="text-xs text-slate-500 dark:text-slate-400">
            Click an example to put it in the search box (it opens in search).
            In the search box, <kbd className="rounded border border-slate-300 px-1 dark:border-slate-600">Enter</kbd> runs the
            query; combine filters with spaces.
          </p>
          {QUERY_EXAMPLE_GROUPS.map((group) => (
            <section key={group.title} className="space-y-1.5">
              <h3 className="text-[11px] font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                {group.title}
              </h3>
              {group.hint && <p className="text-xs text-slate-500 dark:text-slate-400">{group.hint}</p>}
              <div className="flex flex-col gap-1">
                {group.examples.map((ex) => (
                  <button
                    key={ex.query}
                    type="button"
                    data-testid="query-example"
                    data-query={ex.query}
                    onClick={() => pick(ex.query)}
                    className="group flex flex-wrap items-center gap-2 rounded-lg px-2 py-1.5 text-left transition-colors hover:bg-slate-100 focus-visible:bg-slate-100 focus-visible:outline-2 focus-visible:outline-blue-500 dark:hover:bg-slate-800 dark:focus-visible:bg-slate-800"
                  >
                    <code className="rounded bg-slate-100 px-1.5 py-0.5 font-mono text-xs text-blue-700 dark:bg-slate-800 dark:text-blue-300">
                      {ex.query}
                    </code>
                    <span className="text-xs text-slate-500 dark:text-slate-400">{ex.label}</span>
                  </button>
                ))}
              </div>
            </section>
          ))}
        </div>
      </dialog>
    </>
  );
}

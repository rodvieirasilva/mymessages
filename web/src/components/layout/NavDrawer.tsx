import { Link } from '@tanstack/react-router';
import { BrandMark } from '../ui/BrandMark';
import {
  BarChart3,
  ExternalLink,
  MessageSquare,
  MessagesSquare,
  Search,
  Sparkles,
  Users,
  X,
} from 'lucide-react';
import { useEffect } from 'react';

export interface NavDrawerProps {
  open: boolean;
  onClose: () => void;
  account?: string;
}

const NAV_ITEMS = [
  { to: '/dashboard', label: 'Dashboard', testId: 'nav-link-dashboard', icon: BarChart3 },
  { to: '/chats', label: 'Chats', testId: 'nav-link-chats', icon: MessagesSquare },
  { to: '/messages', label: 'Messages', testId: 'nav-link-messages', icon: MessageSquare },
  { to: '/people', label: 'People', testId: 'nav-link-people', icon: Users },
  { to: '/search', label: 'Global Search', testId: 'nav-link-search', icon: Search },
  { to: '/embeddings', label: 'Embeddings', testId: 'nav-link-embeddings', icon: Sparkles },
] as const;

export function NavDrawer({ open, onClose, account }: NavDrawerProps) {
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [open, onClose]);

  if (!open) return null;

  return (
    <div className="fixed inset-0 z-50 flex">
      <div
        onClick={onClose}
        className="fixed inset-0 bg-black/50 backdrop-blur-[1px]"
        aria-hidden="true"
      />
      <aside
        data-testid="nav-drawer"
        aria-label="Primary navigation"
        className="relative z-10 w-72 max-w-[85vw] h-full flex flex-col bg-white dark:bg-slate-900 border-r border-slate-200 dark:border-slate-800 shadow-2xl pb-[env(safe-area-inset-bottom)]"
      >
        <div className="flex items-center justify-between px-4 py-3 border-b border-slate-200 dark:border-slate-800">
          <div className="flex items-center gap-2 font-bold text-slate-900 dark:text-white">
            <BrandMark className="h-6 w-6 shrink-0" />
            <span>mymessages</span>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close navigation menu"
            className="ui-btn-ghost p-2 min-h-[40px] min-w-[40px]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <nav className="flex-1 overflow-y-auto custom-scroll p-3 space-y-1">
          {NAV_ITEMS.map(({ to, label, testId, icon: Icon }) => (
            <Link
              key={to}
              to={to}
              search={account ? { account } : undefined}
              data-testid={testId}
              onClick={onClose}
              activeProps={{
                className: 'bg-blue-600 text-white shadow-sm',
              }}
              inactiveProps={{
                className:
                  'text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800',
              }}
              className="flex items-center gap-3 rounded-xl px-3.5 py-3 min-h-[44px] text-sm font-medium transition-colors"
            >
              <Icon className="h-4 w-4 shrink-0" />
              <span>{label}</span>
            </Link>
          ))}
        </nav>

        <div className="p-3 border-t border-slate-200 dark:border-slate-800">
          <a
            href="/swagger-ui/"
            target="_blank"
            rel="noopener noreferrer"
            data-testid="swagger-link"
            className="flex items-center justify-between rounded-xl px-3.5 py-2.5 min-h-[44px] text-xs font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
          >
            <span>OpenAPI / Swagger UI</span>
            <ExternalLink className="h-3.5 w-3.5" />
          </a>
        </div>
      </aside>
    </div>
  );
}

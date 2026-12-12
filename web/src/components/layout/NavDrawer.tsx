import { Link } from '@tanstack/react-router';
import { BrandMark } from '../ui/BrandMark';
import {
  ArrowUpCircle,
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
import type { UpdateStatus } from '../../api';
import { getVersionLabel } from '../../lib/format';
import { useI18n } from '../../i18n';

export interface NavDrawerProps {
  open: boolean;
  onClose: () => void;
  account?: string;
  update?: UpdateStatus;
}

const NAV_ITEMS = [
  { to: '/dashboard', label: 'Dashboard', testId: 'nav-link-dashboard', icon: BarChart3 },
  { to: '/chats', label: 'Chats', testId: 'nav-link-chats', icon: MessagesSquare },
  { to: '/messages', label: 'Messages', testId: 'nav-link-messages', icon: MessageSquare },
  { to: '/people', label: 'People', testId: 'nav-link-people', icon: Users },
  { to: '/search', label: 'Global Search', testId: 'nav-link-search', icon: Search },
  { to: '/embeddings', label: 'Embeddings', testId: 'nav-link-embeddings', icon: Sparkles },
] as const;

export function NavDrawer({ open, onClose, account, update }: NavDrawerProps) {
  const { t } = useI18n();
  const versionLabel = getVersionLabel();
  const repoUrl = update?.repo_url ?? 'https://github.com/rodvieirasilva/mymessages';
  const currentReleaseUrl = `${repoUrl}/releases/tag/${versionLabel.split(' ')[0]}`;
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
        aria-label={t('nav.primary')}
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
            aria-label={t('nav.closeMenu')}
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

        <div className="p-3 border-t border-slate-200 dark:border-slate-800 space-y-1.5">
          {update?.update_available && update.latest_version && (
            <a
              href={update.release_url}
              target="_blank"
              rel="noopener noreferrer"
              data-testid="nav-update-banner"
              className="flex flex-col gap-0.5 rounded-xl border border-emerald-500/40 bg-emerald-500/10 px-3.5 py-2.5 text-xs text-emerald-800 dark:text-emerald-300 hover:bg-emerald-500/20 transition-colors"
            >
              <span className="flex items-center justify-between font-semibold">
                <span className="inline-flex items-center gap-1.5">
                  <ArrowUpCircle className="h-3.5 w-3.5" aria-hidden="true" />
                  Update available: v{update.latest_version}
                </span>
                <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
              </span>
              <span className="text-[11px] opacity-80">{t('nav.runUpdate')}</span>
            </a>
          )}
          <a
            href="/swagger-ui/"
            target="_blank"
            rel="noopener noreferrer"
            data-testid="swagger-link"
            className="flex items-center justify-between rounded-xl px-3.5 py-2.5 min-h-[40px] text-xs font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
          >
            <span>{t('nav.openapi')}</span>
            <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
          </a>
          <a
            href={currentReleaseUrl}
            target="_blank"
            rel="noopener noreferrer"
            data-testid="github-repo-link"
            title={`View ${versionLabel} on GitHub Releases`}
            className="flex items-center justify-between rounded-xl px-3.5 py-2.5 min-h-[40px] text-xs font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
          >
            <span className="font-mono">{versionLabel}</span>
            <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
          </a>
        </div>
      </aside>
    </div>
  );
}

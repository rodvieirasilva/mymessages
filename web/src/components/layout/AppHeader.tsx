import { Link } from '@tanstack/react-router';
import { BrandMark } from '../ui/BrandMark';
import { ArrowUpCircle, ChevronRight, Menu, Moon, Search, Sun, X } from 'lucide-react';
import type { IngestionStatus, UpdateStatus } from '../../api';
import { getVersionLabel } from '../../lib/format';
import type { AccountSummary, AccountTreeNode } from '../../types';
import { SearchExamples } from '../search/SearchExamples';
import { AccountSwitcher } from './AccountSwitcher';
import { useI18n } from '../../i18n';

export interface AppHeaderProps {
  theme: 'dark' | 'light';
  onToggleTheme: () => void;
  navOpen?: boolean;
  onOpenNav: () => void;
  pageTitle?: string;
  searchValue: string;
  onSearchChange: (val: string) => void;
  onSearchSubmit: () => void;
  onSearchClear: () => void;
  /** Fill the search box from a query example (usually also submits it). */
  onPickExample?: (query: string) => void;
  accounts: AccountSummary[];
  accountTree?: AccountTreeNode[];
  selectedAccount?: string;
  onSelectAccount: (acct: string | undefined) => void;
  ingestion?: IngestionStatus;
  update?: UpdateStatus;
}

export function AppHeader({
  theme,
  onToggleTheme,
  navOpen = false,
  onOpenNav,
  pageTitle = 'Messages',
  searchValue,
  onSearchChange,
  onSearchSubmit,
  onSearchClear,
  onPickExample,
  accounts,
  accountTree,
  selectedAccount,
  onSelectAccount,
  ingestion,
  update,
}: AppHeaderProps) {  const { t } = useI18n();

  const versionLabel = getVersionLabel();
  const repoUrl = update?.repo_url ?? 'https://github.com/rodvieirasilva/mymessages';
  const currentReleaseUrl = `${repoUrl}/releases/tag/${versionLabel.split(' ')[0]}`;
  const pct =
    ingestion && ingestion.scanned_total > 0
      ? Math.min(100, Math.round((ingestion.processed / ingestion.scanned_total) * 100))
      : 0;

  return (
    <header className="shrink-0 z-30 border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 px-3 py-2 sm:px-4">
      <a
        href="#main-content"
        className="sr-only focus:not-sr-only focus:absolute focus:left-2 focus:top-2 focus:z-50 ui-btn-primary"
      >
        {t('nav.skipToContent')}
      </a>
      <div className="flex flex-wrap lg:flex-nowrap items-center gap-2 sm:gap-3">
        <div className="flex items-center gap-2 shrink-0">
          <button
            type="button"
            onClick={onOpenNav}
            data-testid="nav-menu-button"
            aria-label={t('nav.menu')}
            aria-expanded={navOpen}
            className="ui-btn-ghost p-2 min-h-[40px] min-w-[40px]"
          >
            <Menu className="h-4 w-4" />
          </button>
          <nav aria-label="Breadcrumb" className="flex items-center gap-1.5 min-w-0">
            <Link to="/" className="flex items-center gap-2 font-bold text-slate-900 dark:text-white shrink-0">
              <BrandMark className="h-7 w-7 shrink-0" />
              <span className="text-base tracking-tight hidden sm:inline">mymessages</span>
            </Link>
            <ChevronRight className="h-3.5 w-3.5 text-slate-400 shrink-0" aria-hidden="true" />
            <span
              data-testid="header-page-crumb"
              aria-current="page"
              className="text-sm font-semibold text-blue-600 dark:text-blue-400 truncate max-w-[130px] sm:max-w-[180px]"
            >
              {pageTitle}
            </span>
          </nav>
          <a
            href={currentReleaseUrl}
            target="_blank"
            rel="noopener noreferrer"
            data-testid="version-badge"
            title={t('header.versionBadge', { version: versionLabel })}
            className="hidden md:inline-flex items-center rounded-full bg-blue-500/10 border border-blue-500/30 px-2 py-0.5 text-[11px] font-medium text-blue-600 dark:text-blue-400 hover:bg-blue-500/20 transition-colors"
          >
            {versionLabel}
          </a>
          {update?.update_available && update.latest_version && (
            <a
              href={update.release_url}
              target="_blank"
              rel="noopener noreferrer"
              data-testid="update-available-badge"
              title={t('header.updateAvailable', { version: update.latest_version ?? '' })}
              className="hidden lg:inline-flex items-center gap-1 rounded-full bg-emerald-500/15 border border-emerald-500/40 px-2 py-0.5 text-[11px] font-semibold text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/25 transition-colors"
            >
              <ArrowUpCircle className="h-3 w-3" aria-hidden="true" />
              <span>v{update.latest_version}</span>
            </a>
          )}
        </div>

        <form
          onSubmit={(e) => {
            e.preventDefault();
            onSearchSubmit();
          }}
          className="flex flex-1 min-w-[160px] lg:max-w-xl items-center gap-1.5"
        >
          <div className="relative flex-1">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 h-4 w-4 text-slate-400" />
            <input
              id="global-search-input"
              type="text"
              value={searchValue}
              onChange={(e) => onSearchChange(e.target.value)}
              data-testid="search-input"
              placeholder={t('header.searchPlaceholder')}
              className="ui-input min-h-[40px] pl-8 pr-8"
            />
            {searchValue && (
              <button
                type="button"
                onClick={onSearchClear}
                data-testid="clear-search-button"
                aria-label={t('header.clearSearch')}
                className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-1 text-slate-400 hover:text-slate-600 dark:hover:text-slate-200"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            )}
          </div>
          {onPickExample && <SearchExamples onPick={onPickExample} className="shrink-0" />}
          <button
            type="submit"
            data-testid="search-button"
            className="ui-btn-primary min-h-[40px] shrink-0"
          >
            <span className="hidden sm:inline">{t('header.search')}</span>
            <Search className="h-4 w-4 sm:hidden" />
          </button>
        </form>

        <div className="flex items-center gap-1.5 sm:gap-2 shrink-0 ml-auto">
          {ingestion?.active && (
            <Link
              to="/dashboard"
              data-testid="sync-indicator"
              aria-live="polite"
              aria-label="Sync in progress — view dashboard"
              className="inline-flex items-center gap-1.5 rounded-full border border-blue-500/30 bg-blue-500/10 px-2.5 py-1 min-h-[36px] text-xs font-semibold text-blue-600 dark:text-blue-400 animate-pulse hover:bg-blue-500/20 transition-colors"
            >
              ⏳ {ingestion.scanned_total > 0 ? `${pct}%` : 'Syncing'}
            </Link>
          )}

          <AccountSwitcher
            accounts={accounts}
            tree={accountTree}
            selected={selectedAccount}
            onSelect={onSelectAccount}
          />

          <button
            type="button"
            onClick={onToggleTheme}
            data-testid="theme-toggle-button"
            aria-label={t('header.toggleTheme')}
            className="ui-btn-ghost p-2 min-h-[40px] min-w-[40px]"
          >
            {theme === 'dark' ? <Moon className="h-4 w-4" /> : <Sun className="h-4 w-4" />}
          </button>
        </div>
      </div>
    </header>
  );
}

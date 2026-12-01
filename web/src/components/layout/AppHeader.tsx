import { Link } from '@tanstack/react-router';
import { BrandMark } from '../ui/BrandMark';
import { BarChart3, Menu, Moon, Search, Sun, X } from 'lucide-react';
import type { IngestionStatus } from '../../api';
import { getVersionLabel } from '../../lib/format';
import type { AccountSummary, AccountTreeNode } from '../../types';
import { AccountSwitcher } from './AccountSwitcher';

export interface AppHeaderProps {
  theme: 'dark' | 'light';
  onToggleTheme: () => void;
  onOpenNav: () => void;
  searchValue: string;
  onSearchChange: (val: string) => void;
  onSearchSubmit: () => void;
  onSearchClear: () => void;
  accounts: AccountSummary[];
  accountTree?: AccountTreeNode[];
  selectedAccount?: string;
  onSelectAccount: (acct: string | undefined) => void;
  ingestion?: IngestionStatus;
}

export function AppHeader({
  theme,
  onToggleTheme,
  onOpenNav,
  searchValue,
  onSearchChange,
  onSearchSubmit,
  onSearchClear,
  accounts,
  accountTree,
  selectedAccount,
  onSelectAccount,
  ingestion,
}: AppHeaderProps) {
  const versionLabel = getVersionLabel();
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
        Skip to main content
      </a>
      <div className="flex flex-wrap lg:flex-nowrap items-center gap-2 sm:gap-3">
        <div className="flex items-center gap-2 shrink-0">
          <button
            type="button"
            onClick={onOpenNav}
            data-testid="nav-menu-button"
            aria-label="Open navigation menu"
            className="ui-btn-ghost p-2 min-h-[40px] min-w-[40px]"
          >
            <Menu className="h-4 w-4" />
          </button>
          <Link to="/" className="flex items-center gap-2 font-bold text-slate-900 dark:text-white">
            <BrandMark className="h-7 w-7 shrink-0" />
            <span className="text-base tracking-tight hidden sm:inline">mymessages</span>
          </Link>
          <span
            data-testid="version-badge"
            className="hidden xl:inline-flex items-center rounded-full bg-blue-500/10 border border-blue-500/30 px-2 py-0.5 text-[11px] font-medium text-blue-600 dark:text-blue-400"
          >
            {versionLabel}
          </span>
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
              placeholder="Search people, chats, messages (/)..."
              className="ui-input min-h-[40px] pl-8 pr-8"
            />
            {searchValue && (
              <button
                type="button"
                onClick={onSearchClear}
                data-testid="clear-search-button"
                aria-label="Clear search"
                className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-1 text-slate-400 hover:text-slate-600 dark:hover:text-slate-200"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            )}
          </div>
          <button
            type="submit"
            data-testid="search-button"
            className="ui-btn-primary min-h-[40px] shrink-0"
          >
            <span className="hidden sm:inline">Search</span>
            <Search className="h-4 w-4 sm:hidden" />
          </button>
        </form>

        <div className="flex items-center gap-1.5 sm:gap-2 shrink-0 ml-auto">
          <Link
            to="/dashboard"
            data-testid="dashboard-toggle-button"
            activeProps={{ className: 'bg-blue-600 text-white border-blue-600' }}
            inactiveProps={{
              className:
                'bg-slate-100 dark:bg-slate-800 text-slate-700 dark:text-slate-200 border-slate-300 dark:border-slate-700 hover:bg-slate-200 dark:hover:bg-slate-700',
            }}
            className="hidden md:inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 min-h-[40px] text-xs font-medium transition-colors"
          >
            <BarChart3 className="h-4 w-4" />
            <span>Dashboard</span>
            {ingestion?.active && (
              <span
                data-testid="sync-indicator"
                className="inline-flex items-center rounded-full bg-blue-500/20 px-1.5 py-0.5 text-[10px] font-semibold animate-pulse"
              >
                ⏳ {ingestion.scanned_total > 0 ? `${pct}%` : 'Sync'}
              </span>
            )}
          </Link>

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
            aria-label="Toggle theme"
            className="ui-btn-ghost p-2 min-h-[40px] min-w-[40px]"
          >
            {theme === 'dark' ? <Moon className="h-4 w-4" /> : <Sun className="h-4 w-4" />}
          </button>
        </div>
      </div>
    </header>
  );
}

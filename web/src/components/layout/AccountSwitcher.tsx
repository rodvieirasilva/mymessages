import { useEffect, useMemo, useRef, useState } from 'react';
import { ChevronDown, ChevronRight, Folder, FolderOpen, Users } from 'lucide-react';
import type { AccountSummary, AccountTreeNode } from '../../types';

export interface AccountSwitcherProps {
  accounts: AccountSummary[];
  tree?: AccountTreeNode[];
  selected?: string;
  onSelect: (accountId: string | undefined) => void;
}

function countUniqueLeaves(nodes: AccountTreeNode[], seen = new Set<string>()): number {
  for (const n of nodes) {
    if (n.node_type !== 'group') seen.add(n.account_id ?? n.id);
    if (n.children.length > 0) countUniqueLeaves(n.children, seen);
  }
  return seen.size;
}

function findNodeMeta(
  nodes: AccountTreeNode[],
  target?: string,
): { label: string; isGroup: boolean } | undefined {
  if (!target) return undefined;
  for (const node of nodes) {
    if (node.id === target || node.account_id === target) {
      return { label: node.label, isGroup: node.node_type === 'group' };
    }
    const found = findNodeMeta(node.children, target);
    if (found) return found;
  }
  return undefined;
}

interface TreeBranchProps {
  nodes: AccountTreeNode[];
  depth: number;
  parentPath: string;
  selected?: string;
  collapsed: Record<string, boolean>;
  onToggleCollapse: (pathKey: string) => void;
  onChoose: (id: string) => void;
}

function TreeBranch({
  nodes,
  depth,
  parentPath,
  selected,
  collapsed,
  onToggleCollapse,
  onChoose,
}: TreeBranchProps) {
  return (
    <>
      {nodes.map((node) => {
        const pathKey = `${parentPath}/${node.id}`;
        const isGroup = node.node_type === 'group';
        const hasKids = node.children.length > 0;
        const isExpanded = isGroup && hasKids && !collapsed[pathKey];
        const targetId = isGroup ? node.id : (node.account_id ?? node.id);
        const isSelected = selected === targetId;

        return (
          <li
            key={pathKey}
            role="treeitem"
            aria-selected={isSelected}
            aria-expanded={isGroup && hasKids ? isExpanded : undefined}
          >
            <div
              style={{ paddingLeft: `${6 + depth * 14}px` }}
              className={`flex items-center gap-1 pr-2 py-1 rounded-md text-xs ${
                isSelected
                  ? 'bg-blue-50 dark:bg-blue-900/40 text-blue-700 dark:text-blue-200 font-semibold'
                  : 'text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800'
              }`}
            >
              {isGroup && hasKids ? (
                <button
                  type="button"
                  data-testid={`account-toggle-${node.id}`}
                  aria-label={isExpanded ? `Collapse ${node.label}` : `Expand ${node.label}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    onToggleCollapse(pathKey);
                  }}
                  className="p-1 rounded hover:bg-slate-200 dark:hover:bg-slate-700 text-slate-500 shrink-0"
                >
                  {isExpanded ? <ChevronDown className="h-3 w-3" /> : <ChevronRight className="h-3 w-3" />}
                </button>
              ) : (
                <span className="w-5 shrink-0" aria-hidden="true" />
              )}

              <button
                type="button"
                data-testid={`account-option-${node.id}`}
                data-tree-path={pathKey}
                onClick={() => onChoose(targetId)}
                className="flex-1 min-w-0 flex items-center justify-between gap-2 py-1 text-left"
              >
                <span className="flex items-center gap-1.5 min-w-0 truncate">
                  {isGroup ? (
                    isExpanded ? <FolderOpen className="h-3.5 w-3.5 text-amber-500 shrink-0" /> : <Folder className="h-3.5 w-3.5 text-amber-500 shrink-0" />
                  ) : (
                    <Users className="h-3 w-3 text-slate-400 shrink-0" />
                  )}
                  <span className="truncate">{node.label}</span>
                </span>
                <span className="text-[11px] text-slate-400 shrink-0">
                  {node.message_count.toLocaleString()}
                </span>
              </button>
            </div>

            {isGroup && hasKids && isExpanded && (
              <ul role="group" className="space-y-0.5 mt-0.5">
                <TreeBranch
                  nodes={node.children}
                  depth={depth + 1}
                  parentPath={pathKey}
                  selected={selected}
                  collapsed={collapsed}
                  onToggleCollapse={onToggleCollapse}
                  onChoose={onChoose}
                />
              </ul>
            )}
          </li>
        );
      })}
    </>
  );
}

export function AccountSwitcher({ accounts, tree, selected, onSelect }: AccountSwitcherProps) {
  const [open, setOpen] = useState(false);
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  const rootRef = useRef<HTMLDivElement>(null);

  const effectiveTree = useMemo<AccountTreeNode[]>(() => {
    if (tree && tree.length > 0) return tree;
    return accounts.map((acc) => ({
      id: acc.id,
      node_type: 'account',
      label: acc.display_name || acc.alias || acc.id,
      account_id: acc.id,
      message_count: acc.message_count,
      chat_count: acc.chat_count,
      children: [],
    }));
  }, [tree, accounts]);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
    };
    document.addEventListener('mousedown', onDown);
    document.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('mousedown', onDown);
      document.removeEventListener('keydown', onKey);
    };
  }, [open]);

  const activeMeta = findNodeMeta(effectiveTree, selected);
  const label = activeMeta?.label ?? (selected || 'All Accounts');

  return (
    <div ref={rootRef} className="relative">
      <button
        type="button"
        data-testid="account-switcher"
        aria-haspopup="tree"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-700 min-h-[36px]"
      >
        {activeMeta?.isGroup ? (
          <FolderOpen className="h-3.5 w-3.5 text-amber-500 shrink-0" />
        ) : (
          <Users className="h-3.5 w-3.5 text-blue-600 dark:text-blue-400 shrink-0" />
        )}
        <span className="truncate max-w-[110px] sm:max-w-[150px]">{label}</span>
        <ChevronDown className="h-3.5 w-3.5 text-slate-400 shrink-0" />
      </button>

      {open && (
        <div
          data-testid="account-switcher-menu"
          className="absolute right-0 mt-1.5 w-72 sm:w-80 max-w-[calc(100vw-1.5rem)] max-h-[70vh] overflow-y-auto rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 shadow-xl p-1.5 z-50"
        >
          <ul role="tree" aria-label="Accounts" className="space-y-0.5">
            <li role="treeitem" aria-selected={!selected}>
              <button
                type="button"
                data-testid="account-option-all"
                onClick={() => {
                  onSelect(undefined);
                  setOpen(false);
                }}
                className={`w-full flex items-center justify-between px-2.5 py-2 rounded-md text-xs text-left ${
                  !selected
                    ? 'bg-blue-50 dark:bg-blue-900/40 text-blue-700 dark:text-blue-200 font-semibold'
                    : 'text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800'
                }`}
              >
                <span>All Accounts</span>
                <span className="text-[11px] text-slate-400">
                  {accounts.length || countUniqueLeaves(effectiveTree)}
                </span>
              </button>
            </li>
            <TreeBranch
              nodes={effectiveTree}
              depth={0}
              parentPath=""
              selected={selected}
              collapsed={collapsed}
              onToggleCollapse={(key) => setCollapsed((c) => ({ ...c, [key]: !c[key] }))}
              onChoose={(id) => {
                onSelect(id);
                setOpen(false);
              }}
            />
          </ul>
        </div>
      )}
    </div>
  );
}

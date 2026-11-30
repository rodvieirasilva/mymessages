import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { AccountTreeNode } from '../../types';
import { AccountSwitcher } from './AccountSwitcher';

afterEach(cleanup);

const ACCOUNTS = [
  { id: 'alex_phone', name: 'alex_phone', display_name: 'Alex Phone', alias: 'Alex Phone', sources: ['whatsapp'], message_count: 842207, chat_count: 2274 },
  { id: 'carolina_phone', name: 'carolina_phone', display_name: 'Carolina Phone', alias: 'Carolina Phone', sources: ['whatsapp'], message_count: 316936, chat_count: 569 },
  { id: 'shared_tablet', name: 'shared_tablet', display_name: 'Shared Tablet', sources: ['whatsapp'], message_count: 15994, chat_count: 276 },
];

const TREE: AccountTreeNode[] = [
  {
    id: 'alex',
    node_type: 'group',
    label: 'Alex',
    account_id: null,
    message_count: 858201,
    chat_count: 2550,
    children: [
      { id: 'alex_phone', node_type: 'account', label: 'Alex Phone', account_id: 'alex_phone', message_count: 842207, chat_count: 2274, children: [] },
      { id: 'shared_tablet', node_type: 'account', label: 'Shared Tablet', account_id: 'shared_tablet', message_count: 15994, chat_count: 276, children: [] },
    ],
  },
  {
    id: 'carolina',
    node_type: 'group',
    label: 'Carolina',
    account_id: null,
    message_count: 332930,
    chat_count: 845,
    children: [
      { id: 'carolina_phone', node_type: 'account', label: 'Carolina Phone', account_id: 'carolina_phone', message_count: 316936, chat_count: 569, children: [] },
      { id: 'shared_tablet', node_type: 'account', label: 'Shared Tablet', account_id: 'shared_tablet', message_count: 15994, chat_count: 276, children: [] },
    ],
  },
];

describe('AccountSwitcher', () => {
  it('displays All Accounts by default and switches to aliased account (flat fallback)', () => {
    const onSelect = vi.fn();
    render(<AccountSwitcher accounts={ACCOUNTS} selected={undefined} onSelect={onSelect} />);

    const btn = screen.getByTestId('account-switcher');
    expect(btn.textContent).toContain('All Accounts');
    fireEvent.click(btn);

    expect(screen.getByTestId('account-switcher-menu')).toBeTruthy();
    const alexOpt = screen.getByTestId('account-option-alex_phone');
    expect(alexOpt.textContent).toContain('Alex Phone');
    fireEvent.click(alexOpt);

    expect(onSelect).toHaveBeenCalledWith('alex_phone');
  });

  it('allows switching back to All Accounts', () => {
    const onSelect = vi.fn();
    render(<AccountSwitcher accounts={ACCOUNTS} selected="carolina_phone" onSelect={onSelect} />);
    expect(screen.getByTestId('account-switcher').textContent).toContain('Carolina Phone');

    fireEvent.click(screen.getByTestId('account-switcher'));
    fireEvent.click(screen.getByTestId('account-option-all'));
    expect(onSelect).toHaveBeenCalledWith(undefined);
  });

  it('renders nested TreeView with repeated leaves, supports expand/collapse and group selection', () => {
    const onSelect = vi.fn();
    render(<AccountSwitcher accounts={ACCOUNTS} tree={TREE} selected="alex" onSelect={onSelect} />);
    expect(screen.getByTestId('account-switcher').textContent).toContain('Alex');

    fireEvent.click(screen.getByTestId('account-switcher'));
    const tabletInstances = screen.getAllByTestId('account-option-shared_tablet');
    expect(tabletInstances).toHaveLength(2);

    // Collapse Alex group -> removes 1 repeated shared_tablet instance, leaving Carolina's shared_tablet
    fireEvent.click(screen.getByTestId('account-toggle-alex'));
    expect(screen.getAllByTestId('account-option-shared_tablet')).toHaveLength(1);

    // Expand back -> 2 again
    fireEvent.click(screen.getByTestId('account-toggle-alex'));
    expect(screen.getAllByTestId('account-option-shared_tablet')).toHaveLength(2);

    // Selecting group node emits group ID
    fireEvent.click(screen.getByTestId('account-option-carolina'));
    expect(onSelect).toHaveBeenCalledWith('carolina');
  });
});

#!/usr/bin/env node
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT_DIR = path.resolve(__dirname, '..');
const WEB_DIST = path.join(ROOT_DIR, 'web', 'dist');
const PORT = 8797;

let healthPhase = 'loading';

const ACCOUNTS = [
  { id: 'alex_phone', name: 'alex_phone', alias: 'Alex Phone', display_name: 'Alex Phone', sources: ['whatsapp', 'telegram'], message_count: 150, chat_count: 2 },
  { id: 'carolina_phone', name: 'carolina_phone', alias: 'Carolina Phone', display_name: 'Carolina Phone', sources: ['whatsapp'], message_count: 50, chat_count: 1 },
  { id: 'shared_tablet', name: 'shared_tablet', alias: 'Shared Tablet', display_name: 'Shared Tablet', sources: ['whatsapp'], message_count: 10, chat_count: 1 },
];

const ACCOUNT_TREE = [
  {
    id: 'alex', node_type: 'group', label: 'Alex', account_id: null, message_count: 160, chat_count: 3,
    children: [
      { id: 'alex_phone', node_type: 'account', label: 'Alex Phone', account_id: 'alex_phone', message_count: 150, chat_count: 2, children: [] },
      { id: 'shared_tablet', node_type: 'account', label: 'Shared Tablet', account_id: 'shared_tablet', message_count: 10, chat_count: 1, children: [] },
    ],
  },
  {
    id: 'carolina', node_type: 'group', label: 'Carolina', account_id: null, message_count: 60, chat_count: 2,
    children: [
      { id: 'carolina_phone', node_type: 'account', label: 'Carolina Phone', account_id: 'carolina_phone', message_count: 50, chat_count: 1, children: [] },
      { id: 'shared_tablet', node_type: 'account', label: 'Shared Tablet', account_id: 'shared_tablet', message_count: 10, chat_count: 1, children: [] },
    ],
  },
];

function resolveGroupScope(acct) {
  if (!acct) return null;
  if (acct === 'alex') return ['alex_phone', 'shared_tablet'];
  if (acct === 'carolina') return ['carolina_phone', 'shared_tablet'];
  return [acct];
}

const CHATS = [
  { id: 'chat_1', source_id: 'whatsapp', account_id: 'alex_phone', remote_id: '123@s.whatsapp.net', name: 'Alice Smith', is_group: false, message_count: 42, last_message: 'Contract ready', last_timestamp: 1710002400 },
  { id: 'chat_2', source_id: 'whatsapp', account_id: 'carolina_phone', remote_id: '456@s.whatsapp.net', name: 'Family Group', is_group: true, message_count: 50, last_message: 'Dinner at 8', last_timestamp: 1710001800 },
];

const MESSAGES = [
  { id: 'msg_1', source: 'whatsapp', account: 'alex_phone', conversation_id: 'chat_1', conversation_name: 'Alice Smith', sender_id: 'p1', sender_name: 'Alice Smith', timestamp: 1710001000, is_from_me: false, body: 'Contract proposal sent', snippet: 'Contract proposal sent', has_attachments: false, eml_path: '1.eml', attachments: [] },
  { id: 'msg_2', source: 'whatsapp', account: 'carolina_phone', conversation_id: 'chat_2', conversation_name: 'Family Group', sender_id: 'p2', sender_name: 'Carolina', timestamp: 1710001800, is_from_me: true, body: 'Dinner contract signed', snippet: 'Dinner contract signed', has_attachments: false, eml_path: '2.eml', attachments: [] },
];

const PEOPLE = [
  { id: 'p1', display_name: 'Alice Smith', remote_id: '5511999999999', total_messages: 42, chat_count: 1 },
  { id: 'p2', display_name: 'Carolina', remote_id: '5511888888888', total_messages: 50, chat_count: 1 },
];

const MIME_MAP = { '.html': 'text/html', '.js': 'application/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.json': 'application/json' };

const server = http.createServer((req, res) => {
  const url = new URL(req.url, `http://localhost:${PORT}`);
  const p = url.pathname;
  const json = (status, data) => {
    res.writeHead(status, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify(data));
  };

  if (p === '/v1/health') {
    return json(200, healthPhase === 'loading' ? { status: 'loading', phase: 'opening_database', elapsed_ms: 1200 } : { status: 'ok', version: '0.5.0', build_time: '2026-12-01', commit: 'e2e' });
  }
  if (healthPhase === 'loading' && p.startsWith('/v1/')) {
    return json(503, { status: 'loading', message: 'Database is loading' });
  }
  if (p === '/v1/bootstrap') {
    return json(200, {
      status: 'ok',
      version: '0.5.0',
      build_time: '2026-11-29',
      commit: 'e2e',
      accounts: ACCOUNTS,
      tree: ACCOUNT_TREE,
      ingestion: { active: false, phase: 'idle', scanned_total: 0, processed: 0, newly_indexed: 0, last_completed_at: null },
      update: {
        current_version: '0.5.0',
        latest_version: '9.9.9',
        update_available: true,
        release_url: 'https://github.com/rodvieirasilva/mymessages/releases/tag/v9.9.9',
        repo_url: 'https://github.com/rodvieirasilva/mymessages',
      },
    });
  }
  if (p === '/v1/ingestion/status') return json(200, { active: false, phase: 'idle', scanned_total: 0, processed: 0, newly_indexed: 0, last_completed_at: null });
  if (p === '/v1/accounts') return json(200, ACCOUNTS);
  if (p === '/v1/accounts/tree') return json(200, ACCOUNT_TREE);
  if (p === '/v1/stats') {
    const scope = resolveGroupScope(url.searchParams.get('account'));
    return json(200, {
      version: '0.5.0', build_time: '2026-11-29', commit: 'e2e', db_path: '/tmp/test.sqlite3', db_size_bytes: 1048576,
      total_messages: scope ? 160 : 210, sent_messages: 80, received_messages: 120, messages_with_media: 5,
      total_chats: scope ? scope.length : 3, group_chats: 1, direct_chats: 1, total_attachments: 5,
      oldest_timestamp: 1710001000, newest_timestamp: 1710002400,
      top_chats: [{ id: 'chat_1', name: 'Alice Smith', source: 'whatsapp', message_count: 42 }],
      recent_chats: [{ id: 'chat_1', name: 'Alice Smith', source: 'whatsapp', last_message_at: 1710002400, message_count: 42 }],
      media_types: [{ media_type: 'image', count: 5 }],
      accounts: [{ account: 'alex_phone', account_alias: 'Alex Phone', source: 'whatsapp', chat_count: 1, sent_count: 20, received_count: 22, total_count: 42 }],
      sources: [{ source: 'whatsapp', message_count: 200, chat_count: 2 }],
    });
  }
  if (p === '/v1/stats/activity') return json(200, [{ month: '2026-11', sent: 80, received: 120, total: 200 }]);
  if (p === '/v1/chats') {
    const scope = resolveGroupScope(url.searchParams.get('account'));
    return json(200, scope ? CHATS.filter((c) => scope.includes(c.account_id)) : CHATS);
  }
  if (p.endsWith('/info') && p.startsWith('/v1/chats/')) {
    return json(200, {
      id: 'chat_1', source_id: 'whatsapp', account_id: 'alex_phone', account_alias: 'Alex Phone',
      remote_id: '123@s.whatsapp.net', name: 'Alice Smith', is_group: false,
      created_at: '2024-01-10 12:00:00', first_message_at: 1710001000, last_message_at: 1710002400,
      active_days: 5, span_days: 10, total_messages: 42, sent_messages: 20, received_messages: 22,
      messages_with_media: 3, total_attachments: 4, avg_messages_per_active_day: 8.4,
      busiest_day: { date: '2024-03-09', count: 14 },
      participants: [
        { id: 'p1', display_name: 'Alice Smith', remote_id: '5511', message_count: 22, percentage: 52.4, first_message_at: 1710001000, last_message_at: 1710002400 },
        { id: 'p2', display_name: 'Carolina', remote_id: '5512', message_count: 20, percentage: 47.6, first_message_at: 1710001100, last_message_at: 1710002300 },
      ],
      media_types: [{ media_type: 'image', count: 4 }],
      by_hour: Array.from({ length: 24 }, (_, hour) => ({ hour, count: hour === 14 ? 10 : 1 })),
      by_weekday: Array.from({ length: 7 }, (_, weekday) => ({ weekday, count: 6 })),
      monthly_activity: [{ month: '2024-03', sent: 20, received: 22, total: 42 }],
    });
  }
  if (p.endsWith('/participants')) return json(200, [{ id: 'p1', display_name: 'Alice Smith', remote_id: '5511', message_count: 42 }]);
  if (p.startsWith('/v1/chats/') && p.endsWith('/messages')) {
    const limit = Number(url.searchParams.get('limit') || '50');
    const before = url.searchParams.get('before') ? Number(url.searchParams.get('before')) : null;
    const after = url.searchParams.get('after') ? Number(url.searchParams.get('after')) : null;
    // 70 messages newest-first (ts 1710007000 down to 1710000100)
    const all = Array.from({ length: 70 }, (_, idx) => {
      const n = 70 - idx;
      return {
        id: `cmsg_${n}`,
        source: 'whatsapp',
        account: 'alex_phone',
        conversation_id: 'chat_1',
        conversation_name: 'Alice Smith',
        sender_id: n % 2 === 0 ? 'p1' : 'me',
        sender_name: n % 2 === 0 ? 'Alice Smith' : 'Me',
        timestamp: 1710000000 + n * 100,
        is_from_me: n % 2 === 1,
        body: `Message #${n} in Alice conversation`,
        snippet: null,
        has_attachments: false,
        eml_path: `${n}.eml`,
        attachments: [],
      };
    });
    let filtered = all;
    if (before !== null) filtered = filtered.filter((m) => m.timestamp < before);
    if (after !== null) filtered = filtered.filter((m) => m.timestamp > after);
    return json(200, filtered.slice(0, limit));
  }
  if (p.startsWith('/v1/chats/')) return json(200, MESSAGES.slice(0, 1));
  if (p === '/v1/search/facets') {
    return json(200, {
      total_matches: 2,
      chats: [{ id: 'chat_1', name: 'Alice Smith', count: 1 }],
      senders: [{ id: 'p1', name: 'Alice Smith', remote_id: '5511', count: 1 }],
      sources: [{ value: 'whatsapp', count: 2 }],
      media_types: [],
      directions: { sent: 1, received: 1 },
    });
  }
  if (p === '/v1/search/global') {
    const scope = resolveGroupScope(url.searchParams.get('account'));
    const msgs = scope ? MESSAGES.filter((m) => scope.includes(m.account)) : MESSAGES;
    return json(200, { messages: msgs, chats: CHATS, people: PEOPLE });
  }
  if (p === '/v1/search') {
    const scope = resolveGroupScope(url.searchParams.get('account'));
    return json(200, scope ? MESSAGES.filter((m) => scope.includes(m.account)) : MESSAGES);
  }
  if (p === '/v1/people') {
    res.writeHead(200, { 'Content-Type': 'application/json', 'X-Total-Count': String(PEOPLE.length) });
    return res.end(JSON.stringify(PEOPLE));
  }
  if (p.endsWith('/chats') && p.startsWith('/v1/people/')) return json(200, [{ chat_id: 'chat_1', chat_name: 'Alice Smith', source: 'whatsapp', message_count: 42, last_message_at: 1710002400 }]);
  if (p.startsWith('/v1/people/')) return json(200, { ...PEOPLE[0], first_seen: 1710001000, last_seen: 1710002400, sources: ['whatsapp'] });

  let filePath = path.join(WEB_DIST, p === '/' ? 'index.html' : p);
  if (!fs.existsSync(filePath) || fs.statSync(filePath).isDirectory()) filePath = path.join(WEB_DIST, 'index.html');
  fs.readFile(filePath, (err, data) => {
    if (err) { res.writeHead(404); return res.end('Not Found'); }
    res.writeHead(200, { 'Content-Type': MIME_MAP[path.extname(filePath)] || 'application/octet-stream' });
    res.end(data);
  });
});

class CdpClient {
  constructor(wsUrl) {
    this.ws = new WebSocket(wsUrl);
    this.id = 0;
    this.pending = new Map();
    this.events = [];
    this.ready = new Promise((resolve, reject) => {
      this.ws.onopen = resolve;
      this.ws.onerror = reject;
    });
    this.ws.onmessage = (ev) => {
      const msg = JSON.parse(ev.data);
      if (msg.id && this.pending.has(msg.id)) {
        const { resolve, reject } = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        msg.error ? reject(new Error(msg.error.message)) : resolve(msg.result);
      } else if (msg.method) {
        this.events.push(msg);
      }
    };
  }
  async send(method, params = {}) {
    await this.ready;
    const id = ++this.id;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }
  async evalJs(expr) {
    const r = await this.send('Runtime.evaluate', { expression: expr, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails));
    return r.result?.value;
  }
  close() { this.ws.close(); }
}

const waitFor = async (fn, ms = 8000) => {
  const start = Date.now();
  while (Date.now() - start < ms) {
    const v = await fn();
    if (v) return v;
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error('Timeout waiting for condition');
};

server.listen(PORT, async () => {
  const chromiumBin = process.env.CHROMIUM_BIN || (fs.existsSync('/usr/bin/chromium') ? '/usr/bin/chromium' : 'chromium');
  const chrome = spawn(chromiumBin, [
    '--headless', '--no-sandbox', '--disable-gpu', '--remote-debugging-port=0', 'about:blank',
  ]);
  let wsPort;
  await new Promise((resolve, reject) => {
    const onData = (buf) => {
      const m = buf.toString().match(/DevTools listening on ws:\/\/127\.0\.0\.1:(\d+)/);
      if (m) { wsPort = m[1]; resolve(); }
    };
    chrome.stderr.on('data', onData);
    chrome.stdout.on('data', onData);
    setTimeout(() => reject(new Error('Chromium CDP timeout')), 8000);
  });

  const targets = await (await fetch(`http://127.0.0.1:${wsPort}/json/list`)).json();
  const pageTarget = targets.find((t) => t.type === 'page') || targets[0];
  const cdp = new CdpClient(pageTarget.webSocketDebuggerUrl);

  try {
    await cdp.send('Page.enable');
    await cdp.send('Runtime.enable');
    const errors = [];
    cdp.ws.addEventListener('message', (ev) => {
      const m = JSON.parse(ev.data);
      if (m.method === 'Runtime.exceptionThrown') errors.push(JSON.stringify(m.params));
      if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push(JSON.stringify(m.params));
    });

    // 1. Splashscreen loading -> ok transition
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 820, deviceScaleFactor: 1, mobile: false });
    await cdp.send('Page.navigate', { url: `http://localhost:${PORT}/dashboard` });
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="boot-splash"]'))`));
    healthPhase = 'ok';
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="dashboard-view"]'))`));

    // 2. TreeView account switcher (repeated leaves, expand/collapse, group selection)
    await cdp.evalJs(`document.querySelector('[data-testid="account-switcher"]').click()`);
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="account-option-alex"]'))`));
    const repeatedCount = await cdp.evalJs(`document.querySelectorAll('[data-testid="account-option-shared_tablet"]').length`);
    if (repeatedCount !== 2) throw new Error(`Expected 2 repeated shared_tablet tree items, got: ${repeatedCount}`);
    await cdp.evalJs(`document.querySelector('[data-testid="account-toggle-alex"]').click()`);
    const collapsedCount = await cdp.evalJs(`document.querySelectorAll('[data-testid="account-option-shared_tablet"]').length`);
    if (collapsedCount !== 1) throw new Error(`Expected 1 shared_tablet after collapsing Alex group, got: ${collapsedCount}`);
    await cdp.evalJs(`document.querySelector('[data-testid="account-option-alex"]').click()`);
    const acctLabel = await cdp.evalJs(`document.querySelector('[data-testid="account-switcher"]').textContent`);
    if (!acctLabel.includes('Alex')) throw new Error(`Expected Alex group label, got: ${acctLabel}`);
    await waitFor(() => cdp.evalJs(`new URLSearchParams(window.location.search).get('account') === 'alex'`));
    const crumbText = await cdp.evalJs(`document.querySelector('[data-testid="header-page-crumb"]')?.textContent || ''`);
    if (!crumbText.includes('Dashboard')) throw new Error(`Expected Dashboard header breadcrumb, got: ${crumbText}`);
    // Verify clickable version badge + update-available badge + NavDrawer GitHub & update banner
    const verHref = await cdp.evalJs(`document.querySelector('[data-testid="version-badge"]')?.getAttribute('href') || ''`);
    if (!verHref.includes('github.com/')) throw new Error(`Expected version-badge to link to GitHub, got: ${verHref}`);
    const updText = await cdp.evalJs(`document.querySelector('[data-testid="update-available-badge"]')?.textContent || ''`);
    if (!updText.includes('9.9.9')) throw new Error(`Expected update-available-badge v9.9.9, got: ${updText}`);
    await cdp.evalJs(`document.querySelector('[data-testid="nav-menu-button"]').click()`);
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="nav-update-banner"]'))`));
    const ghHref = await cdp.evalJs(`document.querySelector('[data-testid="github-repo-link"]')?.getAttribute('href') || ''`);
    if (!ghHref.includes('github.com/')) throw new Error(`Expected github-repo-link href, got: ${ghHref}`);
    await cdp.evalJs(`document.querySelector('aside[data-testid="nav-drawer"] button[aria-label="Close navigation menu"]').click()`);
    // Switch back to All Accounts and verify ?account= is removed from URL
    await cdp.evalJs(`document.querySelector('[data-testid="account-switcher"]').click()`);
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="account-option-all"]'))`));
    await cdp.evalJs(`document.querySelector('[data-testid="account-option-all"]').click()`);
    await waitFor(() => cdp.evalJs(`!new URLSearchParams(window.location.search).has('account')`));
    const allLabel = await cdp.evalJs(`document.querySelector('[data-testid="account-switcher"]').textContent`);
    if (!allLabel.includes('All')) throw new Error(`Expected All Accounts label after reset, got: ${allLabel}`);
    // Re-select Alex for subsequent scoped checks
    await cdp.evalJs(`document.querySelector('[data-testid="account-switcher"]').click()`);
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="account-option-alex"]'))`));
    await cdp.evalJs(`document.querySelector('[data-testid="account-option-alex"]').click()`);
    await waitFor(() => cdp.evalJs(`new URLSearchParams(window.location.search).get('account') === 'alex'`));

    // 3. Global search & rapid facets
    await cdp.evalJs(`
      const el = document.querySelector('[data-testid="search-input"]');
      const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
      setter.call(el, 'contract');
      el.dispatchEvent(new Event('input', { bubbles: true }));
      document.querySelector('[data-testid="search-button"]').click();
    `);
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="global-search-page"]'))`));
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="facet-chat-chat_1"]'))`));
    await cdp.evalJs(`document.querySelector('[data-testid="facet-chat-chat_1"]').click()`);
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="active-filter-chip"]'))`));

    // 4. Chat Info / Properties panel + participant pie chart
    await cdp.send('Page.navigate', { url: `http://localhost:${PORT}/chats/chat_1` });
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="chat-info-toggle"]'))`));
    await cdp.evalJs(`document.querySelector('[data-testid="chat-info-toggle"]').click()`);
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="chat-info-overview"]'))`));
    await cdp.evalJs(`document.querySelector('[data-testid="chat-info-tab-participants"]').click()`);
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="chat-participants-pie"]'))`));
    await cdp.evalJs(`document.querySelector('[data-testid="chat-info-tab-activity"]').click()`);
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="chat-info-activity"]'))`));

    // 5. Multi-viewport overflow & navigation drawer check (Mobile, Tablet, Desktop)
    for (const vp of [
      { name: 'mobile', width: 390, height: 844, mobile: true },
      { name: 'tablet', width: 768, height: 1024, mobile: true },
      { name: 'desktop', width: 1280, height: 820, mobile: false },
    ]) {
      await cdp.send('Emulation.setDeviceMetricsOverride', { width: vp.width, height: vp.height, deviceScaleFactor: 1, mobile: vp.mobile });
      const overflow = await cdp.evalJs(`document.documentElement.scrollWidth > window.innerWidth`);
      if (overflow) throw new Error(`Horizontal overflow detected on ${vp.name}`);
    }

    // 5. Header Tab order check (left-to-right DOM order)
    const tabIds = await cdp.evalJs(`
      Array.from(document.querySelectorAll('header [data-testid]')).map(e => e.getAttribute('data-testid'))
    `);
    const navIdx = tabIds.indexOf('nav-menu-button');
    const searchIdx = tabIds.indexOf('search-input');
    const acctIdx = tabIds.indexOf('account-switcher');
    if (!(navIdx < searchIdx && searchIdx < acctIdx)) {
      throw new Error(`Invalid header DOM tab order: ${JSON.stringify(tabIds)}`);
    }

    // 6. Multi-page SPA navigation + chat scroll + return-to-chat cache integrity check
    const openNavAndClick = async (testId) => {
      await cdp.evalJs(`document.querySelector('[data-testid="nav-menu-button"]').click()`);
      await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="${testId}"]'))`));
      await cdp.evalJs(`document.querySelector('[data-testid="${testId}"]').click()`);
    };

    // Start in chat_1, verify 50 messages loaded and NEVER empty
    await waitFor(() => cdp.evalJs(`document.querySelectorAll('[data-msg-id]').length >= 50`));
    // Scroll to top to load older page -> expect 70 messages
    await cdp.evalJs(`(() => {
      const c = document.querySelector('[data-testid="messages-container"]');
      c.scrollTop = 0;
      c.dispatchEvent(new Event('scroll'));
    })()`);
    await waitFor(() => cdp.evalJs(`document.querySelectorAll('[data-msg-id]').length === 70`));

    // Navigate through Dashboard -> People -> Search via SPA drawer
    await openNavAndClick('nav-link-dashboard');
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="dashboard-view"]'))`));
    await openNavAndClick('nav-link-people');
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="people-page"]'))`));
    await openNavAndClick('nav-link-search');
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="global-search-page"]'))`));

    // Return to Chats -> open chat_1 again (first return) -> messages must NOT be empty!
    await openNavAndClick('nav-link-chats');
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="chat-item"][href*="/chats/chat_1"]'))`));
    await cdp.evalJs(`document.querySelector('[data-testid="chat-item"][href*="/chats/chat_1"]').click()`);
    await waitFor(() => cdp.evalJs(`document.querySelectorAll('[data-msg-id]').length >= 50`));
    const emptyAfterReturn1 = await cdp.evalJs(`Boolean(document.querySelector('[data-testid="empty-state"]'))`);
    if (emptyAfterReturn1) throw new Error('Chat showed empty state after returning from other pages (round 1)');
    // Scroll down and up
    await cdp.evalJs(`(() => {
      const c = document.querySelector('[data-testid="messages-container"]');
      c.scrollTop = c.scrollHeight;
      c.dispatchEvent(new Event('scroll'));
      c.scrollTop = 100;
      c.dispatchEvent(new Event('scroll'));
    })()`);

    // Navigate away to Dashboard again, then return to chat_1 a second time and scroll again
    await openNavAndClick('nav-link-dashboard');
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="dashboard-view"]'))`));
    await openNavAndClick('nav-link-chats');
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="chat-item"][href*="/chats/chat_1"]'))`));
    await cdp.evalJs(`document.querySelector('[data-testid="chat-item"][href*="/chats/chat_1"]').click()`);
    await waitFor(() => cdp.evalJs(`document.querySelectorAll('[data-msg-id]').length >= 50`));
    const emptyAfterReturn2 = await cdp.evalJs(`Boolean(document.querySelector('[data-testid="empty-state"]'))`);
    if (emptyAfterReturn2) throw new Error('Chat showed empty state after returning from other pages (round 2)');

    // 7. Pointer & touch-action coherence check on buttons
    const btnStyles = await cdp.evalJs(`
      (() => {
        const b = document.querySelector('[data-testid="chat-info-toggle"]');
        const cs = getComputedStyle(b);
        return { cursor: cs.cursor, touchAction: cs.touchAction };
      })()
    `);
    if (btnStyles.cursor !== 'pointer' || btnStyles.touchAction !== 'manipulation') {
      throw new Error(`Expected button cursor:pointer & touch-action:manipulation, got ${JSON.stringify(btnStyles)}`);
    }

    // 8. Click-every-button & rapid chat/page switching anti-stuck-loading stress check
    const assertNotStuckLoading = async (label) => {
      const ok = await waitFor(() => cdp.evalJs(`!document.querySelector('[data-testid="loading-spinner"]')`), 8000).then(() => true).catch(() => false);
      if (!ok) throw new Error(`Stuck loading spinner detected after: ${label}`);
    };
    // Rapid chat_1 -> chat_2 -> chat_1 switching + People drawer + Info tabs + close
    await cdp.evalJs(`document.querySelector('[data-testid="chat-item"][href*="/chats/chat_2"]')?.click()`);
    await assertNotStuckLoading('switch_to_chat_2');
    await cdp.evalJs(`document.querySelector('[data-testid="chat-item"][href*="/chats/chat_1"]')?.click()`);
    await assertNotStuckLoading('switch_back_to_chat_1');
    await cdp.evalJs(`document.querySelector('[data-testid="chat-participants-toggle"]')?.click()`);
    await assertNotStuckLoading('chat_participants_toggle');
    await cdp.evalJs(`document.querySelector('[data-testid="chat-info-toggle"]')?.click()`);
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="chat-info-overview"]'))`));
    await cdp.evalJs(`document.querySelector('[data-testid="chat-info-tab-participants"]')?.click()`);
    await cdp.evalJs(`document.querySelector('[data-testid="chat-info-tab-activity"]')?.click()`);
    await cdp.evalJs(`document.querySelector('[data-testid="chat-info-tab-overview"]')?.click()`);
    await cdp.evalJs(`document.querySelector('[data-testid="chat-info-close"]')?.click()`);
    await assertNotStuckLoading('chat_info_all_tabs');

    // Visit Messages, Embeddings, People (click person + sort), Dashboard (refresh), Theme toggle
    await openNavAndClick('nav-link-messages');
    await assertNotStuckLoading('nav_messages');
    await openNavAndClick('nav-link-people');
    await assertNotStuckLoading('nav_people');
    await cdp.evalJs(`document.querySelector('[data-testid^="person-item-"]')?.click()`);
    await assertNotStuckLoading('person_profile_click');
    await openNavAndClick('nav-link-dashboard');
    await assertNotStuckLoading('nav_dashboard');
    await cdp.evalJs(`document.querySelector('[data-testid="dashboard-refresh-btn"]')?.click()`);
    await assertNotStuckLoading('dashboard_refresh');
    await cdp.evalJs(`document.querySelector('[data-testid="theme-toggle"]')?.click()`);
    await cdp.evalJs(`document.querySelector('[data-testid="theme-toggle"]')?.click()`);

    if (errors.length > 0) throw new Error(`Browser console/runtime errors: ${errors.join('; ')}`);
    console.log('Browser E2E passed (splash, account aliases, global search, rapid facets, multi-page chat cache/scroll, anti-stuck click-all-buttons, pointer/touch, tab order, mobile/tablet/desktop overflow).');
  } finally {
    cdp.close();
    chrome.kill('SIGTERM');
    server.close();
  }
});

#!/usr/bin/env node
/**
 * Anonymized, positional site profiler & bottleneck collector for mymessages.
 * Works against any running mymessages URL without knowing any chat/person/account names.
 *
 * Usage:
 *   node scripts/profile_site.mjs http://192.168.15.18:8765 [--out /tmp/profile.json]
 */
import { spawn } from 'node:child_process';
import fs from 'node:fs';

const BASE_URL = (process.argv[2] || process.env.BASE_URL || 'http://127.0.0.1:8765').replace(/\/$/, '');
const outIdx = process.argv.indexOf('--out');
const OUT_PATH = outIdx > -1 && process.argv[outIdx + 1] ? process.argv[outIdx + 1] : '/tmp/mymessages-profile-report.json';

function anonymizeUrl(raw) {
  try {
    const u = new URL(raw);
    let p = u.pathname.replace(/^\/api/, '');
    p = p.replace(/^\/v1\/(chats|people|attachments|accounts)\/[^/]+/, '/v1/$1/:id');
    const keys = [...new Set([...u.searchParams.keys()])].sort();
    return keys.length ? `${p}?${keys.map((k) => `${k}=<redacted>`).join('&')}` : p;
  } catch {
    return '<unknown>';
  }
}

class CdpClient {
  constructor(wsUrl) {
    this.ws = new WebSocket(wsUrl);
    this.id = 0;
    this.pending = new Map();
    this.ready = new Promise((res, rej) => { this.ws.onopen = res; this.ws.onerror = rej; });
    this.ws.onmessage = (ev) => {
      const msg = JSON.parse(ev.data);
      if (msg.id && this.pending.has(msg.id)) {
        const { resolve, reject } = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        if (msg.error) reject(new Error(msg.error.message));
        else resolve(msg.result);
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
  async evalJs(expression) {
    const r = await this.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails));
    return r.result?.value;
  }
  close() { this.ws.close(); }
}

async function waitFor(fn, timeoutMs = 45000) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    if (await fn()) return true;
    await new Promise((r) => setTimeout(r, 150));
  }
  return false;
}

const chrome = spawn('chromium', [
  '--headless=new', '--no-sandbox', '--disable-gpu', '--remote-debugging-port=0', 'about:blank',
], { stdio: ['ignore', 'pipe', 'pipe'] });

let wsPort = null;
await new Promise((resolve, reject) => {
  const onData = (d) => {
    const m = d.toString().match(/DevTools listening on ws:\/\/127\.0\.0\.1:(\d+)\//);
    if (m) { wsPort = m[1]; resolve(); }
  };
  chrome.stderr.on('data', onData);
  chrome.stdout.on('data', onData);
  setTimeout(() => reject(new Error('Chromium CDP timeout')), 10000);
});

const targets = await (await fetch(`http://127.0.0.1:${wsPort}/json/list`)).json();
const pageTarget = targets.find((t) => t.type === 'page') || targets[0];
const cdp = new CdpClient(pageTarget.webSocketDebuggerUrl);

const steps = [];
const networkEvents = [];
const reqStarts = new Map();

async function runStep(name, fn) {
  const t0 = Date.now();
  let ok = true;
  let note = '';
  try {
    note = (await fn()) || 'ok';
  } catch (e) {
    ok = false;
    note = String(e.message || e);
  }
  const ms = Date.now() - t0;
  steps.push({ step: name, ok, duration_ms: ms, note });
  console.log(`[${ok ? 'OK' : 'WARN'}] ${name}: ${ms}ms (${note})`);
}

try {
  await cdp.send('Page.enable');
  await cdp.send('Runtime.enable');
  await cdp.send('Network.enable');
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 820, deviceScaleFactor: 1, mobile: false });

  cdp.ws.addEventListener('message', (ev) => {
    const m = JSON.parse(ev.data);
    if (m.method === 'Network.requestWillBeSent' && m.params.request.url.includes('/v1/')) {
      reqStarts.set(m.params.requestId, {
        method: m.params.request.method,
        route: anonymizeUrl(m.params.request.url),
        ts: Date.now(),
      });
    }
    if (m.method === 'Network.responseReceived' && reqStarts.has(m.params.requestId)) {
      const info = reqStarts.get(m.params.requestId);
      reqStarts.delete(m.params.requestId);
      const headers = m.params.response.headers || {};
      const st = headers['server-timing'] || headers['Server-Timing'] || null;
      networkEvents.push({
        method: info.method,
        route: info.route,
        status: m.params.response.status,
        duration_ms: Date.now() - info.ts,
        server_timing: st,
      });
    }
  });

  const openNav = async (testId) => {
    await cdp.evalJs(`document.querySelector('[data-testid="nav-menu-button"]')?.click()`);
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="${testId}"]'))`), 5000);
    await cdp.evalJs(`document.querySelector('[data-testid="${testId}"]')?.click()`);
  };

  await runStep('1_boot_dashboard', async () => {
    await cdp.send('Page.navigate', { url: `${BASE_URL}/dashboard` });
    const loaded = await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="dashboard-view"]'))`), 90000);
    return loaded ? 'dashboard_rendered' : 'dashboard_timeout';
  });

  await runStep('2_account_switcher_1st_and_2nd', async () => {
    await cdp.evalJs(`document.querySelector('[data-testid="account-switcher"]')?.click()`);
    await waitFor(() => cdp.evalJs(`document.querySelectorAll('[data-testid^="account-option-"]').length > 0`), 5000);
    const count = await cdp.evalJs(`document.querySelectorAll('[data-testid^="account-option-"]').length`);
    if (count > 1) {
      await cdp.evalJs(`document.querySelectorAll('[data-testid^="account-option-"]')[1]?.click()`);
      await new Promise((r) => setTimeout(r, 800));
    }
    await cdp.evalJs(`document.querySelector('[data-testid="account-switcher"]')?.click()`);
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="account-option-all"]'))`), 5000);
    await cdp.evalJs(`document.querySelector('[data-testid="account-option-all"]')?.click()`);
    return `options=${count}`;
  });

  await runStep('3_chats_open_1st_scroll_info_and_2nd', async () => {
    await openNav('nav-link-chats');
    await waitFor(() => cdp.evalJs(`document.querySelectorAll('[data-testid="chat-item"]').length > 0`), 20000);
    await cdp.evalJs(`document.querySelectorAll('[data-testid="chat-item"]')[0]?.click()`);
    await waitFor(() => cdp.evalJs(`document.querySelectorAll('[data-msg-id]').length > 0`), 20000);
    await cdp.evalJs(`(() => { const c = document.querySelector('[data-testid="messages-container"]'); if (c) { c.scrollTop = 0; c.dispatchEvent(new Event('scroll')); } })()`);
    await new Promise((r) => setTimeout(r, 1000));
    await cdp.evalJs(`document.querySelector('[data-testid="chat-info-toggle"]')?.click()`);
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="chat-info-overview"]'))`), 20000);
    await cdp.evalJs(`document.querySelector('[data-testid="chat-info-tab-participants"]')?.click()`);
    await cdp.evalJs(`document.querySelector('[data-testid="chat-info-tab-activity"]')?.click()`);
    await cdp.evalJs(`document.querySelector('[data-testid="chat-info-toggle"]')?.click()`);
    await cdp.evalJs(`document.querySelectorAll('[data-testid="chat-item"]')[1]?.click()`);
    await waitFor(() => cdp.evalJs(`document.querySelectorAll('[data-msg-id]').length > 0`), 20000);
    return 'chat_1_and_2_profiled';
  });

  await runStep('4_people_open_1st_2nd_and_sort', async () => {
    await openNav('nav-link-people');
    await waitFor(() => cdp.evalJs(`document.querySelectorAll('[data-testid^="person-item-"]').length > 0`), 30000);
    await cdp.evalJs(`document.querySelectorAll('[data-testid^="person-item-"]')[0]?.click()`);
    await new Promise((r) => setTimeout(r, 800));
    await cdp.evalJs(`document.querySelectorAll('[data-testid^="person-item-"]')[1]?.click()`);
    await new Promise((r) => setTimeout(r, 800));
    return 'people_1_and_2_profiled';
  });

  await runStep('5_global_search_generic_terms', async () => {
    await openNav('nav-link-search');
    await waitFor(() => cdp.evalJs(`Boolean(document.querySelector('[data-testid="global-search-page"]'))`), 15000);
    for (const term of ['ok', 'http']) {
      await cdp.evalJs(`(() => {
        const el = document.querySelector('[data-testid="search-input"]');
        if (!el) return;
        const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        setter.call(el, '${term}');
        el.dispatchEvent(new Event('input', { bubbles: true }));
        document.querySelector('[data-testid="search-button"]')?.click();
      })()`);
      await new Promise((r) => setTimeout(r, 1500));
    }
    return 'searched_2_generic_terms';
  });

  await runStep('6_return_to_chat_1_cache_check', async () => {
    await openNav('nav-link-chats');
    await waitFor(() => cdp.evalJs(`document.querySelectorAll('[data-testid="chat-item"]').length > 0`), 15000);
    await cdp.evalJs(`document.querySelectorAll('[data-testid="chat-item"]')[0]?.click()`);
    const hasMsgs = await waitFor(() => cdp.evalJs(`document.querySelectorAll('[data-msg-id]').length > 0`), 15000);
    const isEmpty = await cdp.evalJs(`Boolean(document.querySelector('[data-testid="empty-state"]'))`);
    return `has_msgs=${hasMsgs}, empty_state=${isEmpty}`;
  });

  const promRes = await fetch(`${BASE_URL}/metrics`);
  const prometheus = promRes.ok ? await promRes.text() : null;
  const sqlRes = await fetch(`${BASE_URL}/v1/debug/sql-plans`);
  const sqlPlans = sqlRes.ok ? await sqlRes.json() : null;

  const report = {
    generated_at: new Date().toISOString(),
    steps,
    network_events: networkEvents.sort((a, b) => b.duration_ms - a.duration_ms),
    sql_plans: sqlPlans,
    prometheus_metrics: prometheus,
  };
  fs.writeFileSync(OUT_PATH, JSON.stringify(report, null, 2));
  console.log(`\nSaved anonymized profile report to ${OUT_PATH}`);
  if (sqlPlans?.plans) {
    console.log('\n=== SQL EXPLAIN QUERY PLAN SUMMARY ===');
    for (const p of sqlPlans.plans) {
      console.log(`${p.has_full_table_scan ? '[FULL SCAN]' : '[INDEXED]  '} ${p.name} (${p.endpoint}) -> ${p.plan.join(' | ')}`);
    }
  }
} finally {
  cdp.close();
  chrome.kill('SIGTERM');
}

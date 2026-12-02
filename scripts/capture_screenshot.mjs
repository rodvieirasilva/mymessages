#!/usr/bin/env node
import { spawn, execSync } from 'node:child_process';
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT_DIR = path.resolve(__dirname, '..');
const WEB_DIST = path.join(ROOT_DIR, 'web', 'dist');
const OUTPUT_DIR = path.join(ROOT_DIR, 'docs', 'assets');
const PORT = 8799;

if (!fs.existsSync(OUTPUT_DIR)) {
  fs.mkdirSync(OUTPUT_DIR, { recursive: true });
}

if (!fs.existsSync(path.join(WEB_DIST, 'index.html'))) {
  console.log('Building web bundle first...');
  execSync('npm --prefix web run build', { cwd: ROOT_DIR, stdio: 'inherit' });
}

const SAMPLE_ACCOUNTS = [
  { id: 'personal', name: 'personal', sources: ['whatsapp'], message_count: 198, chat_count: 2 },
  { id: 'work', name: 'work', sources: ['whatsapp', 'folder'], message_count: 18, chat_count: 1 },
];

const SAMPLE_CHATS = [
  { id: 'chat_1', source_id: 'whatsapp', account_id: 'personal', remote_id: '1234567890@s.whatsapp.net', name: 'Alice Smith', is_group: false, message_count: 42, last_message: 'Here is the signed agreement.', last_timestamp: 1710002400 },
  { id: 'chat_2', source_id: 'whatsapp', account_id: 'personal', remote_id: 'group_987@g.us', name: 'Engineering Core Team', is_group: true, message_count: 156, last_message: 'Release v0.2.0 is ready!', last_timestamp: 1710001800 },
  { id: 'chat_3', source_id: 'folder', account_id: 'work', remote_id: 'accounting_export', name: 'Finance & Invoices', is_group: false, message_count: 18, last_message: 'Q1 summary invoice attached.', last_timestamp: 1709998000 },
];

const SAMPLE_MESSAGES = [
  { id: 'msg_1', source: 'whatsapp', account: 'personal', conversation_id: 'chat_1', conversation_name: 'Alice Smith', sender_name: 'Alice Smith', timestamp: 1710001000, is_from_me: false, body: 'Hi! Could you send me the latest contract for the messaging vault?', snippet: 'Hi! Could you send me the latest contract for the messaging vault?', attachments: [] },
  { id: 'msg_2', source: 'whatsapp', account: 'personal', conversation_id: 'chat_1', conversation_name: 'Alice Smith', sender_name: null, timestamp: 1710001500, is_from_me: true, body: 'Sure Alice, here is the proposal with full Maildir and SQLite FTS5 specs.', snippet: 'Sure Alice, here is the proposal with full Maildir and SQLite FTS5 specs.', attachments: [] },
  { id: 'msg_3', source: 'whatsapp', account: 'work', conversation_id: 'chat_3', conversation_name: 'Finance & Invoices', sender_name: 'Alice Smith', timestamp: 1710002400, is_from_me: false, body: 'Thank you! I have reviewed and signed the contract.', snippet: 'Thank you! I have reviewed and signed the <b>contract</b>.', attachments: [{ id: 'att_1', filename: 'vault_contract_2026.pdf', mimetype: 'application/pdf', file_size: 245120, media_type: 'document' }] },
];

const MIME_MAP = {
  '.html': 'text/html',
  '.js': 'application/javascript',
  '.css': 'text/css',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.json': 'application/json',
};

let simulateUpdate = false;
const CURRENT_VERSION = JSON.parse(fs.readFileSync(path.join(ROOT_DIR, 'web', 'package.json'), 'utf8')).version;

const SAMPLE_STATS = {
  version: CURRENT_VERSION,
  build_time: '2026-12-02',
  commit: 'release',
  db_path: './data/messages.sqlite3',
  db_size_bytes: 128 * 1024 * 1024,
  total_messages: 216,
  sent_messages: 94,
  received_messages: 122,
  messages_with_media: 34,
  total_chats: 3,
  group_chats: 1,
  direct_chats: 2,
  total_attachments: 34,
  oldest_timestamp: 1700000000,
  newest_timestamp: 1710002400,
  top_chats: SAMPLE_CHATS.map((c) => ({ id: c.id, name: c.name, source: c.source_id, message_count: c.message_count })),
  recent_chats: SAMPLE_CHATS.map((c) => ({ id: c.id, name: c.name, source: c.source_id, last_message_at: c.last_timestamp, message_count: c.message_count })),
  media_types: [
    { media_type: 'image', count: 18 },
    { media_type: 'document', count: 10 },
    { media_type: 'audio', count: 6 },
  ],
  accounts: [
    { account: 'personal', account_alias: 'Personal', source: 'whatsapp', chat_count: 2, sent_count: 86, received_count: 112, total_count: 198 },
    { account: 'work', account_alias: 'Work', source: 'folder', chat_count: 1, sent_count: 8, received_count: 10, total_count: 18 },
  ],
  sources: [
    { source: 'whatsapp', message_count: 198, chat_count: 2 },
    { source: 'folder', message_count: 18, chat_count: 1 },
  ],
  ingestion: { active: false, phase: 'idle', scanned_total: 0, processed: 0, newly_indexed: 0, last_completed_at: null },
  embeddings: { enabled: false, provider: 'local', model: 'local-minilm-384', dimensions: 384, embedded_messages: 0 },
  monthly_activity: [
    { month: '2026-01', total: 48, sent: 20, received: 28 },
    { month: '2026-02', total: 72, sent: 31, received: 41 },
    { month: '2026-03', total: 96, sent: 43, received: 53 },
  ],
};

const server = http.createServer((req, res) => {
  const url = new URL(req.url, `http://localhost:${PORT}`);
  const pathname = url.pathname;

  if (pathname === '/v1/health') {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    return res.end(JSON.stringify({ status: 'ok', version: CURRENT_VERSION, build_time: '2026-12-02', commit: 'release' }));
  }

  if (pathname === '/v1/bootstrap') {
    const repoUrl = 'https://github.com/rodvieirasilva/mymessages';
    const latest = simulateUpdate ? '0.6.0' : CURRENT_VERSION;
    res.writeHead(200, { 'Content-Type': 'application/json' });
    return res.end(
      JSON.stringify({
        status: 'ok',
        version: CURRENT_VERSION,
        build_time: '2026-12-02',
        commit: 'release',
        accounts: SAMPLE_ACCOUNTS,
        tree: SAMPLE_ACCOUNTS.map((a) => ({
          id: a.id,
          node_type: 'account',
          label: a.name,
          account_id: a.id,
          message_count: a.message_count,
          chat_count: a.chat_count,
          children: [],
        })),
        ingestion: { active: false, phase: 'idle', scanned_total: 0, processed: 0, newly_indexed: 0, last_completed_at: null },
        update: {
          current_version: CURRENT_VERSION,
          latest_version: latest,
          update_available: simulateUpdate,
          release_url: `${repoUrl}/releases/tag/v${latest}`,
          repo_url: repoUrl,
        },
      }),
    );
  }

  if (pathname === '/v1/stats') {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    return res.end(JSON.stringify(SAMPLE_STATS));
  }

  if (pathname === '/v1/ingestion/status') {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    return res.end(JSON.stringify({ active: false, phase: 'idle', scanned_total: 0, processed: 0, newly_indexed: 0, last_completed_at: null }));
  }

  if (pathname === '/v1/accounts') {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    return res.end(JSON.stringify(SAMPLE_ACCOUNTS));
  }

  if (pathname === '/v1/accounts/tree') {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    return res.end(
      JSON.stringify(
        SAMPLE_ACCOUNTS.map((a) => ({
          id: a.id,
          node_type: 'account',
          label: a.name,
          account_id: a.id,
          message_count: a.message_count,
          chat_count: a.chat_count,
          children: [],
        })),
      ),
    );
  }

  if (pathname === '/v1/chats') {
    const rawQ = (url.searchParams.get('query') || '').toLowerCase().trim();
    const source = url.searchParams.get('source');
    const account = url.searchParams.get('account');
    let chats = SAMPLE_CHATS;
    if (source) chats = chats.filter((c) => c.source_id === source);
    if (account) chats = chats.filter((c) => c.account_id === account);
    if (rawQ) {
      const terms = rawQ.split(/\s+/).filter((t) => !t.includes(':') && t.length > 0);
      const searchTerm = terms[0] || rawQ;
      const matchingChatIds = new Set(
        SAMPLE_MESSAGES.filter((m) => m.body.toLowerCase().includes(searchTerm)).map((m) => m.conversation_id),
      );
      chats = chats.filter(
        (c) =>
          c.name.toLowerCase().includes(searchTerm) ||
          c.remote_id.toLowerCase().includes(searchTerm) ||
          matchingChatIds.has(c.id),
      );
    }
    res.writeHead(200, { 'Content-Type': 'application/json' });
    return res.end(JSON.stringify(chats));
  }

  if (pathname === '/v1/search' || pathname.startsWith('/v1/chats/')) {
    const account = url.searchParams.get('account');
    const msgs = account ? SAMPLE_MESSAGES.filter((m) => m.account === account) : SAMPLE_MESSAGES;
    res.writeHead(200, { 'Content-Type': 'application/json' });
    return res.end(JSON.stringify(msgs));
  }

  if (pathname.startsWith('/v1/attachments/')) {
    res.writeHead(200, { 'Content-Type': 'application/pdf' });
    return res.end(Buffer.from('%PDF-1.4 dummy'));
  }

  let filePath = path.join(WEB_DIST, pathname === '/' ? 'index.html' : pathname);
  if (!fs.existsSync(filePath)) {
    filePath = path.join(WEB_DIST, 'index.html');
  }

  const ext = path.extname(filePath);
  const contentType = MIME_MAP[ext] || 'application/octet-stream';

  fs.readFile(filePath, (err, data) => {
    if (err) {
      res.writeHead(404);
      return res.end('Not Found');
    }
    res.writeHead(200, { 'Content-Type': contentType });
    res.end(data);
  });
});

async function capture(theme, outFile) {
  const url = `http://localhost:${PORT}/?theme=${theme}`;
  const chromiumBin = process.env.CHROMIUM_BIN || (fs.existsSync('/usr/bin/chromium') ? '/usr/bin/chromium' : 'chromium');
  const args = ['--headless', '--no-sandbox', '--disable-gpu', '--hide-scrollbars', '--virtual-time-budget=2500', '--window-size=1280,820', `--screenshot=${outFile}`, url];

  return new Promise((resolve, reject) => {
    const child = spawn(chromiumBin, args);
    child.on('close', (code) => {
      if (code === 0) resolve();
      else reject(new Error(`Chromium screenshot failed with code ${code}`));
    });
  });
}

async function captureUpdateDrawer(outFile) {
  const chromiumBin = process.env.CHROMIUM_BIN || (fs.existsSync('/usr/bin/chromium') ? '/usr/bin/chromium' : 'chromium');
  const debugPort = 9235;
  const userDataDir = fs.mkdtempSync('/tmp/mymessages-shot-');
  const child = spawn(
    chromiumBin,
    [
      '--headless=new',
      '--no-sandbox',
      '--disable-gpu',
      '--hide-scrollbars',
      `--remote-debugging-port=${debugPort}`,
      `--user-data-dir=${userDataDir}`,
      '--window-size=1280,820',
      `http://localhost:${PORT}/?theme=dark`,
    ],
    { stdio: 'ignore' },
  );
  try {
    let wsUrl = null;
    for (let i = 0; i < 40; i++) {
      await new Promise((r) => setTimeout(r, 150));
      try {
        const list = await fetch(`http://127.0.0.1:${debugPort}/json/list`).then((r) => r.json());
        const page = list.find((t) => t.type === 'page' && t.webSocketDebuggerUrl);
        if (page) {
          wsUrl = page.webSocketDebuggerUrl;
          break;
        }
      } catch {
        // retry until DevTools is ready
      }
    }
    if (!wsUrl) throw new Error('Failed to connect to Chromium DevTools for update screenshot');

    const ws = new WebSocket(wsUrl);
    await new Promise((resolve, reject) => {
      ws.addEventListener('open', resolve, { once: true });
      ws.addEventListener('error', reject, { once: true });
    });

    let msgId = 1;
    const send = (method, params = {}) =>
      new Promise((resolve, reject) => {
        const id = msgId++;
        const onMsg = (ev) => {
          const data = JSON.parse(ev.data);
          if (data.id === id) {
            ws.removeEventListener('message', onMsg);
            if (data.error) reject(new Error(data.error.message));
            else resolve(data.result);
          }
        };
        ws.addEventListener('message', onMsg);
        ws.send(JSON.stringify({ id, method, params }));
      });

    await send('Emulation.setDeviceMetricsOverride', {
      width: 1280,
      height: 820,
      deviceScaleFactor: 1,
      mobile: false,
    });

    // Wait for menu button, open NavDrawer, and let update banner render
    for (let i = 0; i < 30; i++) {
      const res = await send('Runtime.evaluate', {
        expression: `(() => {
          const btn = document.querySelector('button[aria-label="Open navigation menu"]');
          if (!btn) return false;
          btn.click();
          return true;
        })()`,
        returnByValue: true,
      });
      if (res?.result?.value) break;
      await new Promise((r) => setTimeout(r, 150));
    }
    await new Promise((r) => setTimeout(r, 600));

    const shot = await send('Page.captureScreenshot', { format: 'png' });
    fs.writeFileSync(outFile, Buffer.from(shot.data, 'base64'));
    ws.close();
  } finally {
    child.kill('SIGTERM');
    fs.rmSync(userDataDir, { recursive: true, force: true });
  }
}

server.listen(PORT, async () => {
  console.log(`Preview server listening on port ${PORT}...`);
  try {
    const darkPath = path.join(OUTPUT_DIR, 'screenshot-dark.png');
    const lightPath = path.join(OUTPUT_DIR, 'screenshot-light.png');
    const mainPath = path.join(OUTPUT_DIR, 'screenshot.png');
    const updatePath = path.join(OUTPUT_DIR, 'screenshot-update.png');

    simulateUpdate = false;
    console.log('Capturing dark theme screenshot...');
    await capture('dark', darkPath);
    fs.copyFileSync(darkPath, mainPath);
    console.log(`Saved: ${darkPath} & ${mainPath}`);

    console.log('Capturing light theme screenshot...');
    await capture('light', lightPath);
    console.log(`Saved: ${lightPath}`);

    simulateUpdate = true;
    console.log('Capturing simulated update-available screenshot (header + NavDrawer)...');
    await captureUpdateDrawer(updatePath);
    console.log(`Saved: ${updatePath}`);

    console.log('Screenshot capture complete!');
  } catch (err) {
    console.error('Failed to capture screenshot:', err);
  } finally {
    server.close();
  }
});

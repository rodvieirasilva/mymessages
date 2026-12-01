import http from 'k6/http';
import { check, group, sleep } from 'k6';

/**
 * Anonymized, positional Grafana k6 performance profile for mymessages.
 * Dynamically discovers the 1st/2nd account, chat, and person — zero hardcoded names.
 *
 * Usage:
 *   k6 run -e BASE_URL=http://192.168.15.18:8765 tests/perf/k6_profile.js
 *   k6 run --vus 4 --duration 30s -e BASE_URL=http://127.0.0.1:8765 tests/perf/k6_profile.js
 */
const BASE_URL = (__ENV.BASE_URL || 'http://127.0.0.1:8765').replace(/\/$/, '');

export const options = {
  vus: Number(__ENV.VUS || 1),
  iterations: Number(__ENV.ITERATIONS || 2),
  thresholds: {
    http_req_failed: ['rate<0.05'],
    'http_req_duration{endpoint:health}': ['p(95)<500'],
    'http_req_duration{endpoint:bootstrap}': ['p(95)<5000'],
    'http_req_duration{endpoint:chats_fast}': ['p(95)<3000'],
    'http_req_duration{endpoint:chat_messages}': ['p(95)<3000'],
  },
};

export default function () {
  let firstChatId = null;
  let firstPersonId = null;

  group('boot', () => {
    const h = http.get(`${BASE_URL}/v1/health`, { tags: { endpoint: 'health' } });
    check(h, { 'health 200': (r) => r.status === 200 });

    const b = http.get(`${BASE_URL}/v1/bootstrap`, { tags: { endpoint: 'bootstrap' } });
    check(b, {
      'bootstrap 200': (r) => r.status === 200,
      'bootstrap has Server-Timing': (r) => Boolean(r.headers['Server-Timing']),
    });
  });

  group('chats', () => {
    const list = http.get(`${BASE_URL}/v1/chats?limit=50&offset=0&include_last_message=false`, {
      tags: { endpoint: 'chats_fast' },
    });
    check(list, {
      'chats 200': (r) => r.status === 200,
      'chats has X-Total-Count': (r) => Boolean(r.headers['X-Total-Count']),
    });
    try {
      const arr = list.json();
      if (Array.isArray(arr) && arr.length > 0) firstChatId = arr[0].id;
    } catch (_) {}

    if (firstChatId) {
      const msgs = http.get(`${BASE_URL}/v1/chats/${encodeURIComponent(firstChatId)}/messages?limit=50`, {
        tags: { endpoint: 'chat_messages' },
      });
      check(msgs, { 'chat messages 200': (r) => r.status === 200 });

      const info = http.get(`${BASE_URL}/v1/chats/${encodeURIComponent(firstChatId)}/info`, {
        tags: { endpoint: 'chat_info' },
      });
      check(info, { 'chat info 200': (r) => r.status === 200 });
    }
  });

  group('people', () => {
    const list = http.get(`${BASE_URL}/v1/people?limit=50&offset=0`, {
      tags: { endpoint: 'people_list' },
    });
    check(list, {
      'people 200': (r) => r.status === 200,
      'people has X-Total-Count': (r) => Boolean(r.headers['X-Total-Count']),
    });
    try {
      const arr = list.json();
      if (Array.isArray(arr) && arr.length > 0) firstPersonId = arr[0].id;
    } catch (_) {}

    if (firstPersonId) {
      const prof = http.get(
        `${BASE_URL}/v1/people/${encodeURIComponent(firstPersonId)}?include_chats=true`,
        { tags: { endpoint: 'person_profile' } },
      );
      check(prof, { 'person profile 200': (r) => r.status === 200 });
    }
  });

  group('search_and_dashboard', () => {
    const s = http.get(`${BASE_URL}/v1/search/global?query=ok&limit=8&include_facets=true`, {
      tags: { endpoint: 'search_global' },
    });
    check(s, { 'global search 200': (r) => r.status === 200 });

    const st = http.get(`${BASE_URL}/v1/stats?include_activity=true&activity_limit=12`, {
      tags: { endpoint: 'stats' },
      timeout: '180s',
    });
    check(st, { 'stats 200': (r) => r.status === 200 });
  });

  sleep(0.2);
}

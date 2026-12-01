import http from 'k6/http';
import { check, group, sleep } from 'k6';

/**
 * Comprehensive anonymized, positional Grafana k6 performance profile for mymessages.
 * Covers all read endpoints: boot, accounts/tree, fields, chats pagination, message
 * pagination (initial + before + around), chat participants & info, people pagination
 * & sort, person profile/chats, search + facets + global, stats + activity, embeddings
 * projection, and Prometheus /metrics — zero hardcoded names.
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
    'http_req_duration{endpoint:bootstrap}': ['p(95)<3000'],
    'http_req_duration{endpoint:chats_fast}': ['p(95)<2000'],
    'http_req_duration{endpoint:chat_messages}': ['p(95)<2000'],
    'http_req_duration{endpoint:people_list}': ['p(95)<2000'],
  },
};

export default function () {
  let firstAccountId = null;
  let firstChatId = null;
  let firstPersonId = null;
  let oldestTs = null;
  let midTs = null;

  group('boot_and_metadata', () => {
    const h = http.get(`${BASE_URL}/v1/health`, { tags: { endpoint: 'health' } });
    check(h, { 'health 200': (r) => r.status === 200 });

    const b = http.get(`${BASE_URL}/v1/bootstrap`, { tags: { endpoint: 'bootstrap' } });
    check(b, {
      'bootstrap 200': (r) => r.status === 200,
      'bootstrap has Server-Timing': (r) => Boolean(r.headers['Server-Timing']),
    });
    try {
      const data = b.json();
      if (Array.isArray(data.accounts) && data.accounts.length > 0) firstAccountId = data.accounts[0].id;
    } catch (_) {}

    check(http.get(`${BASE_URL}/v1/accounts/tree`, { tags: { endpoint: 'account_tree' } }), { 'tree 200': (r) => r.status === 200 });
    check(http.get(`${BASE_URL}/v1/fields`, { tags: { endpoint: 'fields' } }), { 'fields 200': (r) => r.status === 200 });
    check(http.get(`${BASE_URL}/v1/ingestion/status`, { tags: { endpoint: 'ingestion' } }), { 'ingestion 200': (r) => r.status === 200 });
  });

  group('chats_and_message_pagination', () => {
    const p1 = http.get(`${BASE_URL}/v1/chats?limit=50&offset=0&include_last_message=false`, {
      tags: { endpoint: 'chats_fast' },
    });
    check(p1, {
      'chats page1 200': (r) => r.status === 200,
      'chats has X-Total-Count': (r) => Boolean(r.headers['X-Total-Count']),
    });
    try {
      const arr = p1.json();
      if (Array.isArray(arr) && arr.length > 0) firstChatId = arr[0].id;
    } catch (_) {}

    check(
      http.get(`${BASE_URL}/v1/chats?limit=50&offset=50&include_last_message=false`, { tags: { endpoint: 'chats_page2' } }),
      { 'chats page2 200': (r) => r.status === 200 },
    );

    if (firstAccountId) {
      check(
        http.get(`${BASE_URL}/v1/chats?account=${encodeURIComponent(firstAccountId)}&limit=50&include_last_message=false`, {
          tags: { endpoint: 'chats_scoped' },
        }),
        { 'chats scoped 200': (r) => r.status === 200 },
      );
    }

    if (firstChatId) {
      const m1 = http.get(`${BASE_URL}/v1/chats/${encodeURIComponent(firstChatId)}/messages?limit=50`, {
        tags: { endpoint: 'chat_messages' },
      });
      check(m1, { 'chat messages 200': (r) => r.status === 200 });
      try {
        const msgs = m1.json();
        if (Array.isArray(msgs) && msgs.length > 0) {
          oldestTs = msgs[msgs.length - 1].timestamp;
          midTs = msgs[Math.floor(msgs.length / 2)].timestamp;
        }
      } catch (_) {}

      if (oldestTs) {
        check(
          http.get(`${BASE_URL}/v1/chats/${encodeURIComponent(firstChatId)}/messages?limit=50&before=${oldestTs}`, {
            tags: { endpoint: 'chat_messages_before' },
          }),
          { 'chat messages before 200': (r) => r.status === 200 },
        );
      }
      if (midTs) {
        check(
          http.get(`${BASE_URL}/v1/chats/${encodeURIComponent(firstChatId)}/messages?limit=50&around=${midTs}`, {
            tags: { endpoint: 'chat_messages_around' },
          }),
          { 'chat messages around 200': (r) => r.status === 200 },
        );
      }

      check(
        http.get(`${BASE_URL}/v1/chats/${encodeURIComponent(firstChatId)}/participants`, { tags: { endpoint: 'chat_participants' } }),
        { 'chat participants 200': (r) => r.status === 200 },
      );
      check(
        http.get(`${BASE_URL}/v1/chats/${encodeURIComponent(firstChatId)}/info`, { tags: { endpoint: 'chat_info' } }),
        { 'chat info 200': (r) => r.status === 200 },
      );
    }
  });

  group('people_pagination_and_profile', () => {
    const p1 = http.get(`${BASE_URL}/v1/people?limit=50&offset=0`, { tags: { endpoint: 'people_list' } });
    check(p1, {
      'people page1 200': (r) => r.status === 200,
      'people has X-Total-Count': (r) => Boolean(r.headers['X-Total-Count']),
    });
    try {
      const arr = p1.json();
      if (Array.isArray(arr) && arr.length > 0) firstPersonId = arr[0].id;
    } catch (_) {}

    check(
      http.get(`${BASE_URL}/v1/people?limit=50&offset=50&sort=name`, { tags: { endpoint: 'people_page2_name' } }),
      { 'people page2 sort=name 200': (r) => r.status === 200 },
    );

    if (firstPersonId) {
      check(
        http.get(`${BASE_URL}/v1/people/${encodeURIComponent(firstPersonId)}?include_chats=true`, {
          tags: { endpoint: 'person_profile' },
        }),
        { 'person profile 200': (r) => r.status === 200 },
      );
    }
  });

  group('search_dashboard_embeddings_metrics', () => {
    check(
      http.get(`${BASE_URL}/v1/search?limit=50&offset=0`, { tags: { endpoint: 'messages_recent_p1' } }),
      { 'messages recent p1 200': (r) => r.status === 200 },
    );
    check(
      http.get(`${BASE_URL}/v1/search?limit=50&offset=50`, { tags: { endpoint: 'messages_recent_p2' } }),
      { 'messages recent p2 200': (r) => r.status === 200 },
    );
    check(
      http.get(`${BASE_URL}/v1/search?query=ok&limit=30&offset=0`, { tags: { endpoint: 'search_fts' } }),
      { 'search fts 200': (r) => r.status === 200 },
    );
    check(
      http.get(`${BASE_URL}/v1/search/facets?query=ok`, { tags: { endpoint: 'search_facets' } }),
      { 'search facets 200': (r) => r.status === 200 },
    );
    check(
      http.get(`${BASE_URL}/v1/search/global?query=ok&limit=8&mode=keyword&include_facets=true`, { tags: { endpoint: 'search_global' } }),
      { 'global search 200': (r) => r.status === 200 },
    );
    check(
      http.get(`${BASE_URL}/v1/stats?include_activity=true&activity_limit=12`, { tags: { endpoint: 'stats' }, timeout: '120s' }),
      { 'stats 200': (r) => r.status === 200 },
    );
    check(
      http.get(`${BASE_URL}/v1/stats/activity?limit=12`, { tags: { endpoint: 'stats_activity' } }),
      { 'stats activity 200': (r) => r.status === 200 },
    );
    check(
      http.get(`${BASE_URL}/v1/embeddings/projection?limit=50`, { tags: { endpoint: 'embeddings_projection' } }),
      { 'embeddings projection 200': (r) => r.status === 200 },
    );
    check(
      http.get(`${BASE_URL}/metrics`, { tags: { endpoint: 'prometheus_metrics' } }),
      { 'metrics 200': (r) => r.status === 200 },
    );
  });

  sleep(0.2);
}

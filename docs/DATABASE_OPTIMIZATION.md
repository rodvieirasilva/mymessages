# Database & Ingestion Optimization Guide

`mymessages` uses SQLite with FTS5 and optional vector embeddings. Depending on where your database lives (local SSD/NVMe vs. SMB/NAS network share), you can tune `[ingestion]` and `[[storages]]` in `mymessages.toml` for maximum throughput and zero-latency searches.

---

## 1. Local Disk / SSD (`WAL` Mode + Separate Read Connection)

When `messages.sqlite3` is stored on a local filesystem (Linux ext4/xfs or Windows NTFS), enable **WAL** (`Write-Ahead Logging`) and a **separate read-only connection** so HTTP searches never wait on background ingestion or embedding writes:

```toml
[[storages]]
name = "sqlite"
type = "sqlite"
enabled = true
path = "file:///path/to/messages.sqlite3?journal_mode=WAL"

[ingestion]
batch_size = 500
io_workers = 0                  # 0 = auto-detect CPU core count
sqlite_cache_kb = 64000         # 64 MB page cache
sqlite_synchronous = "NORMAL"   # safe & fast in WAL mode
separate_read_connection = true # lock-free concurrent HTTP reads
batch_yield_ms = 5
```

### Configurable SQLite PRAGMAs (`[ingestion]`)
All SQLite connection settings are configurable in `mymessages.toml` (zero hardcoded constants):
- `sqlite_cache_kb = 32000` (writer page cache in KiB; ~32 MB)
- `sqlite_read_cache_kb = 8000` (per-reader page cache in KiB; ~8 MB)
- `sqlite_read_pool_size = 4` (concurrent read-only WAL connections, clamped `1..=16`)
- `sqlite_mmap_size_mb = 0` (`0` = disabled, safer on SMB/NAS; set `256` on local NVMe SSD)
- `sqlite_busy_timeout_ms = 5000`
- `sqlite_synchronous = "NORMAL"`
- `check_integrity_on_startup = false` (default uses an instant O(1) `sqlite_master` check; set `true` to run full B-tree `PRAGMA quick_check(1)` on boot)
- `PRAGMA temp_store = MEMORY;`, `PRAGMA foreign_keys = ON;`, and `PRAGMA optimize;` on clean shutdown
- `BEGIN IMMEDIATE` for all batch write transactions (`index_messages_batch` and `insert_embeddings_batch`)

---

## 2. Materialized Summary Tables & Search Top-K (`Migrations 008–010`)

For multi-gigabyte vaults (1M+ messages), `mymessages` maintains incremental indexes and trigger-maintained summary tables automatically via idempotent migrations:
- **Covering Indexes (`008`, `009`)**: `messages(account_id, source_id)`, `messages(account_id, timestamp, is_from_me)`, `attachments(media_type, message_id)`, `message_embeddings(message_id)`, and `conversations(account_id)`.
- **Trigger-Maintained Summary Tables (`010_materialized_stats`)**: `conversation_stats`, `contact_stats`, `contact_conv_pairs`, and `monthly_stats` are kept in exact sync via `AFTER INSERT` / `AFTER DELETE` triggers on `messages`. `/v1/stats`, `/v1/chats`, `/v1/people`, and `/v1/bootstrap` query these O(chats/contacts) tables instead of scanning millions of rows (30×–138× speedup on multi-GB vaults).
- **Bounded FTS5 & Vector Top-K (`[search]`)**:
  ```toml
  [search]
  fts5_enabled = true
  fts_candidate_limit = 500   # Max FTS5 candidates before timestamp sort (UI default)
  vector_top_k = 50           # Max top-K vector similarity results (hybrid/semantic)
  vector_scan_limit = 5000    # Max embedding rows scanned in Pass 1 (0 = unlimited)
  global_default_limit = 8    # Default per-group limit in /v1/search/global
  facets_sample_limit = 2000  # Max matched rows sampled for search facets
  ```
  All `[search]` limits serve as UI/default values and can be overridden per request via REST API (`/v1/search`, `/v1/search/global`), MCP (`search_messages`), and CLI (`mymessages search`).
- **Zero-N+1 Batched Hydration**:
  - Search results, vector search results, and chat message windows hydrate attachments in a **single batched `json_each` query** instead of per-message attachment queries.
  - Facets aggregate all 5 buckets in **1 SQL pass** instead of 5 repeated CTE scans.
  - Vector search runs **two-pass zero-allocation scoring** (Pass 1 scans `(message_id, vector)` only up to `vector_scan_limit`; Pass 2 hydrates only the top-`K` rows).
- **Observability & Bottleneck Diagnostics (`[observability]`)**:
  - `prometheus_enabled = true` exposes counters, gauges, and latency histograms at `GET /metrics`.
  - Every `/v1/*` response includes `Server-Timing` headers (visible in browser DevTools → Network → Timing) and logs requests slower than `slow_query_ms`.
  - `debug_sql_explain = true` (only compiled in debug builds or `--features debug-tools`) exposes `GET /v1/debug/sql-plans` with live SQLite `EXPLAIN QUERY PLAN` output.

---

## 3. Network / SMB / NAS Mounts (`DELETE` Mode or RAM `memory_mode`)

SMB/CIFS mounts do **not** support SQLite `WAL` safely across hosts. For NAS-hosted vaults:

- **Option A (Default, Safe)**: omit `?journal_mode=WAL` (defaults to `DELETE`) and keep `separate_read_connection = false`.
- **Option B (High-Speed RAM Mode)**: run SQLite in `:memory:` and atomically snapshot to the NAS on an interval:

```toml
[ingestion]
memory_mode = true
disk_sync_interval_seconds = 60
```

---

## 3. Maintenance (`PRAGMA optimize` & `VACUUM`)

- **`PRAGMA optimize;`**: runs automatically on graceful shutdown (`SIGINT`/`SIGTERM`).
- **`VACUUM;`**: if you ever delete large amounts of data, run `sqlite3 messages.sqlite3 "VACUUM;"` while the server is stopped to reclaim free pages.

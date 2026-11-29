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

### Built-in SQLite PRAGMAs
`mymessages` automatically applies:
- `PRAGMA busy_timeout = 5000;`
- `PRAGMA cache_size = -64000;` (64 MB)
- `PRAGMA temp_store = MEMORY;`
- `PRAGMA mmap_size = 268435456;` (256 MB memory-mapped I/O)
- `PRAGMA foreign_keys = ON;`
- `PRAGMA optimize;` on clean shutdown
- `BEGIN IMMEDIATE` for all batch write transactions (`index_messages_batch` and `insert_embeddings_batch`)

---

## 2. Network / SMB / NAS Mounts (`DELETE` Mode or RAM `memory_mode`)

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

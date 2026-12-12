# AI Developer & Coding Guide (`AGENTS.md`)

This guide defines the engineering standards, architecture, and quality gates for autonomous AI agents (Antigravity, Claude Code, Cursor, Cline, Copilot, Goose) developing and modifying the `mymessages` codebase.

---

## 1. Core Architecture & Philosophy

`mymessages` is a local-first personal messaging vault, Maildir RFC 5322 archiver, and SQLite FTS5 full-text search engine with an embedded Axum HTTP API, static TypeScript frontend, and native MCP server.

```mermaid
flowchart TD
    subgraph Ingestion["Ingestion Layer"]
        WAHA["WAHA Adapter (Webhook)"]
        EVO["Evolution Adapter (Webhook)"]
        DIR["Folder Adapter (Files)"]
    end

    subgraph Pipeline["Storage Pipeline"]
        PIPE["StoragePipeline"]
        MD_SINK["MaildirSink (RFC 5322 .eml)"]
        SQL_SINK["SqliteSink (FTS5 Index)"]
    end

    subgraph Presentation["Access Layer"]
        CLI["Clap CLI (mymessages)"]
        API["Axum HTTP (/v1/*)"]
        MCP["MCP Server (stdio)"]
        WEB["Static UI (TypeScript / CSS)"]
    end

    Ingestion --> PIPE
    PIPE --> MD_SINK
    PIPE --> SQL_SINK
    SQL_SINK --> CLI
    SQL_SINK --> API
    SQL_SINK --> MCP
    API --> WEB
```

### Key Principles
1. **Maildir is the Source of Truth**: Incoming messages and attachments are saved as standard RFC 5322 `.eml` files. If the SQLite database is lost, the entire vault can be reconstructed via `mymessages reindex --from maildir --to db`.
2. **Vault is Strictly for Querying Stored Messages**: `mymessages` queries only already stored and indexed messages. It NEVER dispatches live outgoing messages, nor does it access adapters (WAHA, Evolution, etc.) during queries. If users or agents need to access adapters or dispatch messages, they interact with the adapter directly.
3. **Dual Agent Integration**: Users can choose how AI assistants query `mymessages`:
   - **MCP Server** (`mymessages mcp` over `stdio`) — documented in [docs/MCP.md](docs/MCP.md).
   - **CLI / HTTP Skill** (`mymessages search` or `/v1/*`) — documented in [skills/mymessages/SKILL.md](skills/mymessages/SKILL.md).

---

## 2. Non-Negotiable Rules for AI Agents

All AI agents writing code in this repository MUST strictly follow these rules:

### Rule 1: Always Use `mise` for Tasks
Never invoke raw tool commands when a task exists in [.mise.toml](.mise.toml). Always use `mise run <task>`:
```bash
mise run test        # Run all unit tests (Rust + Web)
mise run lint        # Run clippy, Biome (TS/React/a11y), jscpd (.jscpd.json), and actionlint
mise run a11y        # Run automated WCAG 2.1 (axe-core) accessibility tests
mise run coverage    # Enforce >= 80% coverage on Rust & Web
mise run e2e         # Run end-to-end integration tests
mise run build       # Build web assets and release binary
mise run screenshot  # Capture dark and light WebUI screenshots
mise run gif         # Generate animated GIF of real-time search
mise run favicon     # Regenerate favicon.ico + apple-touch-icon.png from SVG logos
mise run dev         # Run development backend server
mise run web:dev     # Run frontend Vite dev server
```

### Rule 2: Minimum 80% Test Coverage Gate (Before Every Commit & Push)
- **Threshold**: All code additions must maintain **>= 80% line coverage** for both Rust and the Web frontend.
- **Verification**: Always execute `mise run coverage` **before committing and pushing**.
- **Test IDs**: Declare `data-testid` attributes in UI components strictly for E2E and unit tests (`getByTestId` / `[data-testid=...]`); **never query `data-testid` in production application code** (they are automatically stripped from production Web builds).
- **Coverage Commands**:
  - Rust: `cargo llvm-cov --fail-under-lines 80`
  - Web: `npm --prefix web run test:coverage` (vitest v8 reporter)
- Both unit tests and end-to-end (`tests/e2e_*.rs`) tests are required.

### Rule 3: Keep Files Short and Modular
- **Strict Limit**: Keep all files short (**< 150–200 lines**).
- Avoid monolithic files or catch-all modules.
- Split large structures into dedicated files (e.g. separate protocol, tools, and server in `src/mcp/`; separate routes, handlers, and state in `src/api/`).

### Rule 4: No Hardcoded Constants & High Configurability
- Never hardcode ports, URLs, paths, or storage flags in logic.
- Everything must be configurable via [mymessages.toml](mymessages.toml) or CLI arguments.
- Default port is **`8765`** (never common defaults like `8080`, `3000`, or `8000`).

### Rule 5: API Route Versioning (`/v1/`)
- All new REST endpoints must reside under `/v1/` (e.g. `/v1/search`, `/v1/chats`, `/v1/webhook/waha`).
- Backward compatibility aliases under `/api/v1/` must be maintained for existing integrations.
- Document all routes with `utoipa` annotations for OpenAPI 3.1 generation.

### Rule 6: Non-Root Execution & Security
- Never run production containers or daemons as `root`.
- The [Dockerfile](Dockerfile) uses Alpine 3.21 with non-root user `appuser:appgroup` (UID/GID `10001`).

### Rule 7: MCP Stdio Hygiene
- When `mymessages mcp` is running, standard output (`stdout`) is strictly reserved for JSON-RPC 2.0 messages.
- All tracing, logging, and error output MUST write to standard error (`stderr`):
  ```rust
  tracing_subscriber::fmt().with_writer(std::io::stderr).init();
  ```

### Rule 8: Git & Commit Standards
- Follow Conventional Commits: `feat:`, `fix:`, `docs:`, `test:`, `refactor:`, `chore:`.
- In all user communications and PR descriptions, use clickable `file://` Markdown links for file references.

### Rule 9: Web UI Automation & Complete Release Checklist
- **Preserve Automation Contracts**: The Web UI (React + TanStack Router + TanStack Query + Tailwind CSS v4) must preserve URL query hydration (`?q=...&account=...&source=...&media_type=...&has_media=...`), multiline wrapping on `.search-facets-bar`, and `data-testid` / `data-facet-group` / `data-facet-value` attributes relied on by `scripts/capture_screenshot.mjs` and `scripts/generate_demo_gif.mjs`.
- **Full Release Procedure**: Whenever cutting a release, follow every step in [docs/RELEASING.md](docs/RELEASING.md):
  1. Bump version in `Cargo.toml`, `Cargo.lock`, `web/package.json`, `src/api/openapi.rs`, and `README.md`.
  2. Run `mise run test` and `mise run coverage` (>= 80% Rust & Web).
  3. Regenerate UI assets via `mise run screenshot` and `mise run gif`, and verify the GIF reflects live filtering.
  4. Run `mise run build`, commit all changes, create annotated tag `vX.Y.Z`, and push `git push origin master --tags`.

### Rule 10: Incremental Database Migrations (Never Delete the Vault DB)
- **Never delete or reset** the user's SQLite database when adding tables, columns, or indexes.
- All schema changes MUST be **incremental and idempotent** via `MIGRATIONS` in [src/index/migrations.rs](src/index/migrations.rs) (`schema_migrations` table).

### Rule 11: BFF, REST API, MCP & CLI Coherence
- `/v1/*` serves as both the **Backend-for-Frontend (BFF)** for the Web UI and the public REST API alongside **MCP** (`src/mcp/`) and **CLI** (`src/cli/`).
- Whenever adding or changing queries, filters, pagination, or recursive account-group scoping, keep **REST API, MCP tools, CLI, and Web UI coherent** by sharing core index functions in `src/index/`.
- Optimize for the frontend using **opt-in BFF query parameters or aggregate endpoints** (e.g. `GET /v1/bootstrap`, `?include_last_message=false`, `?include_activity=true`, `?include_facets=true`, `?include_chats=true`) so the Web UI minimizes round-trips and DB scans while preserving sensible defaults for external API and MCP callers.

### Rule 12: Performance Testing, Debug Builds & Bottleneck Diagnosis
- **Zero Debug Leakage in Production**:
  - `GET /v1/debug/sql-plans` (live SQLite `EXPLAIN QUERY PLAN` + slow request log) is strictly build-gated behind `#[cfg(any(debug_assertions, feature = "debug-tools"))]` and returns **`404`** in standard release builds (`mise run build`, `mise run build-windows`).
  - `data-testid` attributes are stripped from production Web builds (`mise run web:build`) and preserved only in debug builds (`VITE_KEEP_TESTIDS=1`, `mise run web:build:debug`).
- **How to Profile & Diagnose Bottlenecks**:
  1. Inspect `Server-Timing` response headers on any `/v1/*` request and Prometheus histograms at `GET /metrics` (`[observability] prometheus_enabled = true`).
  2. Build with `--features debug-tools` (`mise run build-windows:debug` or `cargo run -- serve`) + `[observability] debug_sql_explain = true` and query `GET /v1/debug/sql-plans` to verify zero unexpected full table scans on `messages`.
  3. Run the anonymized performance suites against any live or local instance:
     ```bash
     BASE_URL=http://127.0.0.1:8765 mise run perf:hurl   # Hurl API smoke & timing checks
     BASE_URL=http://127.0.0.1:8765 mise run perf:k6     # Grafana k6 load & SLA thresholds
     BASE_URL=http://127.0.0.1:8765 mise run perf:site   # Headless Chromium browser profiler
     ```
  4. When optimizing slow queries (especially on large DBs over SMB/NAS), prefer materialized trigger-maintained tables (`src/index/materialized.rs`), covering indexes, batched `json_each` hydration (zero N+1 loops), `tokio::task::spawn_blocking` on heavy DB work, bounded `AppState` response caching, and configurable top-K limits in `[search]`.

### Rule 13: Always Fake Phone Numbers and Names
- **Never use real personal data** in code, tests, fixtures, docs, examples, comments or commit messages. Always use clearly fictional values:
  - phones: `5511999990000`, `5511888880000`, `+55 11 99999-0000`
  - names: `Alice`, `Bob`, `Example Corp`
  - accounts/sessions: `acct_a`, `phone_a`, `device_one`
- Real numbers, names, accounts and credentials belong only in untracked local configuration on the deployment host (`~/.credentials`, the NAS `mymessages.windows.toml`) - never in the repository.
- When adding an example or test that needs a phone/name, copy the fake ones above instead of a real contact from the vault.

---

## 3. Directory Layout

```
.
├── .github/workflows/       # CI (coverage, lint, debug/release) and Release (binaries & GHCR)
├── .gitleaks.toml           # Secret scanning rules
├── .jscpd.json              # Duplicate-code detection config (Rust & TypeScript)
├── .mise.toml               # Mise task runner & tool versions
├── AGENTS.md                # This engineering rules guide
├── Cargo.toml               # Rust package configuration
├── Dockerfile               # Alpine 3.21 non-root production container
├── docker-compose.yml       # Local container compose setup
├── docs/                    # Architecture, DB Optimization, MCP, Adapters, Release guides
│   ├── ADAPTERS.md          # Ingestion adapters specification
│   ├── ARCHITECTURE.md      # Deep architecture & storage design
│   ├── DATABASE_OPTIMIZATION.md # SQLite PRAGMAs, materialized stats & top-K tuning
│   ├── MCP.md               # Model Context Protocol configuration & tools
│   ├── RELEASING.md         # SemVer release checklist
│   ├── ROADMAP.md           # Project phases & roadmap
│   └── assets/              # WebUI dark/light screenshots & animated demo GIF
├── mymessages.toml          # Default runtime configuration
├── scripts/                 # Headless Chromium E2E, screenshot & GIF automation
├── skills/                  # Agent skills for CLI / HTTP interaction
│   └── mymessages/          # Query skill via CLI & HTTP API (/v1/*)
├── src/                     # Rust backend source
│   ├── adapters/            # Ingestion adapters (UBack, Evolution, WAHA, Folder)
│   ├── api/                 # Axum HTTP routes, BFF, metrics, debug SQL plans & OpenAPI
│   ├── cli/                 # Clap CLI subcommands & background pollers
│   ├── config/              # TOML configuration & credentials parser
│   ├── index/               # SQLite FTS5, materialized stats, vectors, PCA, Lucene/DSL
│   ├── mcp/                 # Native MCP server & read-only tools
│   ├── models/              # Canonical domain entities
│   ├── storage/             # RFC 5322 Maildir, EML serializer, storage sinks
│   ├── lib.rs               # Core library entrypoint
│   └── main.rs              # CLI executable entrypoint
├── tests/                   # Rust E2E integration tests, sample messages & perf suites
│   ├── perf/                # Anonymized Hurl, Grafana k6 & Chromium browser profilers
│   └── test_messages/       # Sample fixtures for folder adapter tests
└── web/                     # React + TypeScript frontend (Vite, Vitest, Biome, axe-core)
```

---

## 4. Testing & Verification Checklist

Before creating a commit or opening a pull request, run:

1. `mise run secrets` — Ensure zero leaked credentials or secrets (`gitleaks`).
2. `mise run lint` — Ensure `clippy`, `biome`, `jscpd` (`.jscpd.json`), and `actionlint` pass.
3. `mise run test` — Ensure all unit tests (and secret scan) pass.
4. `mise run e2e` — Ensure end-to-end sync, search, and static file tests pass.
5. `mise run coverage` — Confirm line coverage is `>= 80%` on both Rust and Web.
6. `mise run build` — Verify production web bundle and Rust release binary compile without warnings.

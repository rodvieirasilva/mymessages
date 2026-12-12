---
name: mymessages
description: Query, search, and inspect already stored personal messages, conversation history, and attachments from the mymessages vault using either the CLI (mymessages search) or HTTP REST endpoints (/v1/*).
---

# `mymessages` Query Skill (CLI & HTTP)

Use this skill when an LLM needs to query, search, or inspect already stored personal messages, conversation history, or attachments from the local `mymessages` vault.

> [!IMPORTANT]
> **Query-Only Vault**:
> `mymessages` is strictly for querying **already stored messages** indexed from local Maildir archives and SQLite FTS5.
> - This skill and the MCP server do **NOT** access WAHA, Evolution, or any other live adapter.
> - If an adapter or live messaging service needs to be accessed or configured, access that adapter directly. `mymessages` does not send live messages or query live gateway states.

---

## MCP Server vs. Skill

Users can choose how an LLM interacts with `mymessages`:

| Option | When to Choose | Interface | Documentation |
| :--- | :--- | :--- | :--- |
| **Option A: Native MCP Server** | Client supports Model Context Protocol (Claude Desktop, Claude Code, Cursor) | `mymessages mcp` over `stdio` | [docs/MCP.md](../../docs/MCP.md) |
| **Option B: Query Skill** | Client operates via terminal bash commands or HTTP REST calls (curl/fetch) | **CLI** & **HTTP REST** (`/v1/*`) | *This file (`SKILL.md`)* |

Both options expose the exact same search and retrieval capabilities over the local database and Maildir archive.

---

## Method 1: Querying via CLI (`mymessages`)

When the LLM has terminal access to execute local commands:

### 1. Search Messages (`mymessages search`)
```bash
# Basic full-text search
mymessages search "invoice"

# Lucene string query with sender, dates, and media filters
mymessages search "contract from:Alice after:2024-01-01 type:document"

# Search within a specific conversation / chat
mymessages search "budget" --chat "1234567890@c.us"

# Filter by source identifier (e.g. whatsapp, folder)
mymessages search "meeting" --source whatsapp --limit 10

# Filter for messages with media attachments
mymessages search "contract" --has-media true --media-type document

# Filter by date ranges
mymessages search "proposal" --from-date 2024-01-01 --to-date 2024-06-30

# Hybrid or semantic vector search with per-query RAG overrides & inline context
mymessages search "budget approval" --mode hybrid --vector-top-k 25 --vector-scan-limit 5000 --hybrid-weight 0.6 --context-messages 2 --json

# Multi-filter lists (avoid N+1 calls across accounts, chats, sources, or media types)
mymessages search "contract" --accounts "phone_a,phone_b" --chat-ids "c1,c2" --media-types "document,image" --limit 20 --offset 0

# Specify a custom config file
mymessages search "project" --config ./mymessages.toml
```

**CLI Output Format**:
The command prints matched messages with timestamp, sender, conversation name, snippet, and attached filenames.

### 2. Inspect Vault Statistics (`mymessages stats`)
```bash
# View total messages, indexed conversations, and storage status
mymessages stats
```

---

## Method 2: Querying via HTTP API (`/v1/*`)

When querying over HTTP (default port `8765`, configurable in `mymessages.toml`), `mymessages` supports the safe HTTP **`QUERY`** method (IETF standard) and **`POST`** with an Elasticsearch-compatible JSON body, or standard **`GET`** with query parameters:

### 1. HTTP `QUERY` Method (Elasticsearch JSON Query DSL)
Send complex boolean, range, type, and arbitrary metadata filters in the request body:

```bash
# Complex Boolean + Filter + Range Query
curl -X QUERY "http://localhost:8765/v1/search" \
  -H "Content-Type: application/json" \
  -d '{
    "query": {
      "bool": {
        "must": [
          { "match": { "body": "quarterly earnings" } }
        ],
        "filter": [
          { "term": { "source": "whatsapp" } },
          { "term": { "media_type": "document" } },
          { "term": { "is_from_me": false } },
          { "term": { "metadata.session": "default" } },
          {
            "range": {
              "timestamp": {
                "gte": 1704067200,
                "lte": 1710000000
              }
            }
          }
        ]
      }
    },
    "sort": [{ "timestamp": "desc" }],
    "limit": 20
  }' | jq .
```

### 2. Full-Text, Hybrid & Semantic Search (`GET /v1/search` & `GET /v1/search/global`)
Query parameters (all optional; `[search]` in `mymessages.toml` sets UI/default values, while API callers can override every RAG knob per request):
- `query`: Lucene query string (supports `from:`, `chat:`, `type:`, `after:`, `before:`, `meta.*:`, `is:incoming`, `has:media`)
- `source` / `sources`: Single source or comma-separated list (e.g. `whatsapp,folder`)
- `account` / `accounts`: Single account/group or comma-separated list
- `chat_id` / `chat_ids`: Single conversation ID or comma-separated list
- `sender_id` / `sender_ids`: Single sender contact ID or comma-separated list
- `has_media`: `true` or `false`
- `media_type` / `media_types`: Single media type or comma-separated list (`image,document`)
- `is_from_me`: `true` (outgoing) or `false` (incoming)
- `from_date` / `to_date`: Date bounds (`YYYY-MM-DD`, RFC 3339 or unix seconds; a plain `to_date` includes the whole day) - same as `after:` / `before:` in the query string
- `mode`: `keyword` (default FTS5), `hybrid` (FTS5 + vector RRF), or `semantic` (pure vector)
- `fts_candidate_limit`: Per-request override for max FTS5 candidates (default: 500)
- `vector_top_k`: Per-request override for vector top-K results (default: 50)
- `vector_scan_limit`: Per-request override for Pass 1 embedding scan cap (`0` = unlimited, default: 5000)
- `hybrid_weight`: Per-request override for RRF vector weight (`0.0`–`1.0`, default: 0.5)
- `context_messages`: Attach `±N` surrounding messages from the same chat inline (max 10) to avoid N+1 chat history fetches
- `limit` / `offset`: Pagination parameters (default: `limit=50`, `offset=0`)

```bash
# Lucene query string via GET
curl -s "http://localhost:8765/v1/search?query=contract+from:Alice+type:document" | jq .

# Hybrid RAG search with per-request top-K, multi-chat filter, and inline ±2 message context
curl -s "http://localhost:8765/v1/search?query=budget&mode=hybrid&chat_ids=c1,c2&vector_top_k=20&hybrid_weight=0.6&context_messages=2" | jq .
```

**Response Format**:
```json
[
  {
    "id": "msg_001",
    "source": "whatsapp",
    "conversation_id": "conv_123",
    "conversation_name": "Project Alpha",
    "sender_name": "Alice",
    "timestamp": 1710000000,
    "body": "Here is the signed contract.",
    "is_from_me": false,
    "snippet": "Here is the signed <mark>contract</mark>.",
    "attachments": [
      {
        "id": "att_456",
        "filename": "contract.pdf",
        "mimetype": "application/pdf",
        "file_size": 1048576,
        "media_type": "document"
      }
    ]
  }
]
```

### 2. List Conversations (`GET /v1/chats`)
```bash
# List all indexed conversations
curl -s "http://localhost:8765/v1/chats" | jq .

# Filter conversations by source
curl -s "http://localhost:8765/v1/chats?source=whatsapp" | jq .
```
**Response Format**:
```json
[
  {
    "id": "conv_123",
    "source_id": "whatsapp",
    "remote_id": "1234567890@s.whatsapp.net",
    "name": "Alice Smith",
    "is_group": false,
    "message_count": 42,
    "last_message": "See you tomorrow!",
    "last_timestamp": 1710000500
  }
]
```

### 3. Retrieve Conversation Timeline (`GET /v1/chats/{id}/messages`)
```bash
# Retrieve recent 30 messages in a chat
curl -s "http://localhost:8765/v1/chats/conv_123/messages?limit=30" | jq .

# Backward pagination using before timestamp cursor
curl -s "http://localhost:8765/v1/chats/conv_123/messages?limit=30&before=1710000000" | jq .
```

### 4. Fetch Stored Attachment (`GET /v1/attachments/{id}`)
```bash
# Download/stream stored attachment binary
curl -s "http://localhost:8765/v1/attachments/att_456" -o contract.pdf
```

### 5. Vault Stats & Live Ingestion Progress (`GET /v1/stats`)
```bash
curl -s "http://localhost:8765/v1/stats" | jq .
```

### 6. Indexed & Facetable Fields (`GET /v1/fields`)
Returns all searchable/facetable fields, Lucene keys, and whether wildcard (`*` / `%`) matching is supported:
```bash
curl -s "http://localhost:8765/v1/fields" | jq .
```

### 7. API Documentation
- **OpenAPI 3.1 Spec**: `http://localhost:8765/api-docs/openapi.json`
- **Swagger UI**: `http://localhost:8765/swagger-ui/`

---

## Recommended LLM Query Workflows

### Workflow 1: Answering Questions About Past Conversations
1. Run `mymessages search "<query>"` (CLI) or `GET /v1/search?query=<query>` (HTTP).
2. If context around a message is needed, retrieve the surrounding timeline via `GET /v1/chats/{chat_id}/messages`.
3. Synthesize the answer citing sender, date/time, and exact message text accurately.

### Workflow 2: Finding Files, Photos, or Documents
1. Search with media filter: `GET /v1/search?query=<term>&has_media=true&media_type=document`.
2. Locate the matching attachment in the response (`id`, `filename`, `mimetype`).
3. If the file content or binary is needed, fetch it via `GET /v1/attachments/{id}`.

### Workflow 3: Browsing Recent Activity
1. List chats via `GET /v1/chats` to view active contacts, groups, and message counts.
2. Select a target conversation and inspect its recent timeline via `GET /v1/chats/{id}/messages`.

---

## Installing the Skill in Antigravity (`agy`)

### Option 1: Global Installation (All Projects)
Install globally in `~/.gemini/config/skills/`:
```bash
mkdir -p ~/.gemini/config/skills/mymessages
cp skills/mymessages/SKILL.md ~/.gemini/config/skills/mymessages/
```

### Option 2: Project Installation
Install in the project's `.agents/skills/`:
```bash
mkdir -p .agents/skills/mymessages
cp skills/mymessages/SKILL.md .agents/skills/mymessages/
```

Once installed, `agy` discovers the skill and queries `mymessages search` or the `/v1/*` HTTP API when answering questions about stored messages.

---

### Hybrid & Vector Search Parameters (`/v1/search`, `/v1/search/global`, MCP `search_messages` & CLI `mymessages search`)
When `[search.vector]` is enabled in `mymessages.toml`, callers can control both search backends and exact RAG retrieval counts per request (overriding `[search]` defaults):
- `mode` (`string`, default `"keyword"`): shorthand for backend selection — `"keyword"` (FTS5 only), `"hybrid"` (FTS5 + vector RRF), or `"semantic"` (pure vector).
- `use_fts5` (`bool`, default `true`): explicitly enable/disable SQLite FTS5 keyword search.
- `use_vector` (`bool`, default `false`): explicitly enable/disable semantic vector similarity search.
- `merge_results` (`bool`, default `true`): merge FTS5 + Vector rankings using Reciprocal Rank Fusion (RRF).
- `fts_candidate_limit` (`integer`, default `500`, max `10000`): max FTS5 candidates fetched before timestamp sorting/RRF merging.
- `vector_top_k` (`integer`, default `50`, max `500`): max top-K semantic vector matches returned by vector search.
- `vector_scan_limit` (`integer`, default `5000`, `0` = unlimited): max embedding rows scanned in Pass 1 before top-K hydration.
- `hybrid_weight` (`float`, default `0.5`, range `0.0`–`1.0`): RRF blend weight (`0.0` = 100% FTS5, `1.0` = 100% vector).
- `limit` / `offset` (`integer`, default `50` / `0`): final page size (after RRF merge) and pagination offset.
- `context_messages` (`integer`, default `0`, max `10`): attach `±N` surrounding messages from the same chat inline per result.
- `facets_sample_limit` (`integer`, default `2000`): max matched rows sampled for `/v1/search/facets` & `/v1/search/global?include_facets=true`.

> Requesting `mode=hybrid`/`semantic` or `use_vector=true` when `search.vector.enabled = false` (or `use_fts5=true` when `fts5_enabled = false`) returns `400 Bad Request` / `Invalid request`.

### 2D PCA Embedding Projection (`GET /v1/embeddings/projection` & MCP `get_embeddings_projection`)
```bash
# Project up to 500 message embeddings into 2D (x, y) coordinates via PCA (supports optional account/group filter)
curl "http://localhost:8765/v1/embeddings/projection?source=whatsapp&account=default&limit=500"
```

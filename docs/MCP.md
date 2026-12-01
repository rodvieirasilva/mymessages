# Model Context Protocol (MCP) Guide

`mymessages` includes a native Model Context Protocol (MCP) server supporting both **`stdio`** (local subprocess) and **`http`** (REST/JSON-RPC 2.0) transports. AI assistants such as Claude Desktop, Claude Code, Cursor, Goose, and Antigravity can search and retrieve archived messages.

---

## 1. Principles & Capabilities

- **Strictly Read-Only**: The MCP server is dedicated solely to querying existing messages and attachments stored in the local SQLite index and Maildir archive. It never dispatches messages or communicates with adapters.
- **Transports**:
  - **`stdio`**: Runs as a local subprocess (`mymessages mcp`), communicating via JSON-RPC 2.0 lines on standard I/O.
  - **`http`**: Exposed on the HTTP server at `POST /v1/mcp` (or `/api/v1/mcp`) accepting standard JSON-RPC 2.0 requests.

### Available Tools

#### `search_messages`
Full-text, hybrid (FTS5 + vector RRF), or semantic vector search with Lucene query syntax or Elasticsearch-style JSON Query DSL, list filters, per-request RAG overrides, and optional inline context windows.
- `query` *(string, optional)*: Keywords or Lucene query (e.g. `"invoice from:Alice after:2024-01-01"`).
- `query_dsl` *(object, optional)*: Elasticsearch JSON Query DSL object (`{"bool": {"must": [...], "filter": [...]}}`).
- `from_date` / `to_date` *(string, optional)*: Date filters (e.g. `"2024-01-01"`).
- `sender` / `sender_id` / `sender_ids` *(string or string[], optional)*: Filter by sender name or one/multiple contact IDs.
- `source` / `sources` *(string or string[], optional)*: Filter by one or multiple adapter sources (e.g. `["whatsapp", "folder"]`).
- `account` / `accounts` *(string or string[], optional)*: Filter by one or multiple account/group IDs (omit to search across all accounts).
- `chat_id` / `chat_ids` *(string or string[], optional)*: Restrict search to one or multiple conversation IDs.
- `has_media` *(boolean, optional)*: Restrict to messages with attachments.
- `media_type` / `media_types` *(string or string[], optional)*: Filter by one or multiple media types (`["image", "document"]`).
- `is_from_me` *(boolean, optional)*: `true` for sent messages, `false` for received.
- `metadata` *(object, optional)*: Key-value map of arbitrary metadata filters.
- `mode` *(string, optional)*: `"keyword"` (default FTS5), `"hybrid"` (FTS5 + vector RRF), or `"semantic"` (pure vector).
- `fts_candidate_limit` *(integer, optional)*: Per-request RAG override for max FTS5 candidates (default: 500).
- `vector_top_k` *(integer, optional)*: Per-request RAG override for top-K vector results (default: 50).
- `vector_scan_limit` *(integer, optional)*: Per-request RAG override for Pass 1 embedding scan cap (`0` = unlimited, default: 5000).
- `hybrid_weight` *(number, optional)*: Per-request RAG override for RRF vector weight (`0.0`–`1.0`, default: 0.5).
- `context_messages` *(integer, optional)*: Attach `±N` surrounding messages from the same chat inline (max 10) to avoid N+1 `get_chat_history` calls.
- `limit` / `offset` *(integer, optional)*: Pagination (default: `limit=20`, max 100, `offset=0`).

#### `list_accounts` & `get_account_tree`
List all indexed accounts or retrieve the hierarchical tree of account groups and leaf accounts with rolled-up counts.

#### `list_chats`
List conversations and group chats with message counts and last activity.
- `source` *(string, optional)*: Filter by source (e.g. `"whatsapp"`).
- `account` *(string, optional)*: Filter by account or group ID.
- `query` *(string, optional)*: Filter by contact name, phone/remote_id, or message text.
- `limit` / `offset` *(integer, optional)*: Pagination.
- `include_last_message` *(boolean, optional)*: Set `false` for faster index-only listing.

#### `get_chat_history`
Chronological message history for a given conversation.
- `chat_id` *(string, required)*: Conversation ID or remote JID.
- `limit` *(integer, optional)*: Message count (default: 30).
- `before` / `after` / `around` *(integer, optional)*: Timestamp cursors for pagination or anchored context.

#### `get_chat_info`
Detailed properties, participant breakdown, media counts, and activity statistics for one or multiple conversations.
- `chat_id` *(string, optional)*: Single conversation unique ID.
- `chat_ids` *(string[], optional)*: Batch list of conversation IDs (avoids N+1 calls).

#### `list_people` & `get_person_profile`
List ranked contacts or fetch one/multiple people's profiles and top conversations in a single call.
- `get_person_profile` accepts `person_id` *(string)* or `person_ids` *(string[])*, plus optional `account`, `source`, `include_chats`.

#### `get_attachment_info`
Metadata and local Maildir `.eml` relative path for one or multiple attachments in a single SQL query.
- `attachment_id` *(string, optional)*: Single attachment unique identifier.
- `attachment_ids` *(string[], optional)*: Batch list of attachment IDs (avoids N+1 calls).

#### `get_vault_stats` & `get_embeddings_projection`
Retrieve aggregate vault statistics (optionally scoped to an account/group) or 2D PCA projections of stored message embeddings.

---

## 2. Installation: `stdio` Transport

In `stdio` mode, the client launches `mymessages mcp` as a subprocess.

### Claude Desktop (`~/.config/Claude/claude_desktop_config.json`)
```json
{
  "mcpServers": {
    "mymessages": {
      "command": "mymessages",
      "args": ["mcp", "--config", "./mymessages.toml"]
    }
  }
}
```

### Cursor (`.cursor/mcp.json` or Settings > Features > MCP)
```json
{
  "mcpServers": {
    "mymessages": {
      "command": "mymessages",
      "args": ["mcp", "--config", "./mymessages.toml"]
    }
  }
}
```

### Claude Code CLI
```bash
claude mcp add --transport stdio mymessages -- mymessages mcp --config ./mymessages.toml
```

### Antigravity / `agy` (`~/.gemini/config/mcp_config.json`)
```json
{
  "mcpServers": {
    "mymessages": {
      "command": "mymessages",
      "args": ["mcp", "--config", "./mymessages.toml"]
    }
  }
}
```

### Goose / Cline
Configure an MCP stdio server with:
- **Executable**: `mymessages` (or `/usr/local/bin/mymessages`)
- **Arguments**: `["mcp", "--config", "./mymessages.toml"]`

---

## 3. Installation: `http` Transport

In `http` mode, `mymessages` runs as a daemon/server (`mymessages serve`), exposing the MCP endpoint at `http://localhost:8765/v1/mcp`.

### Start the Server
```bash
mymessages serve --port 8765
```

### Claude Code CLI
```bash
claude mcp add --transport http mymessages http://localhost:8765/v1/mcp
```

### Antigravity / `agy` (`~/.gemini/config/mcp_config.json`)
```json
{
  "mcpServers": {
    "mymessages": {
      "url": "http://localhost:8765/v1/mcp"
    }
  }
}
```

### Claude Desktop via HTTP Bridge (`mcp-remote`)
When Claude Desktop runs on a separate machine or prefers an HTTP bridge:
```json
{
  "mcpServers": {
    "mymessages": {
      "command": "npx",
      "args": ["-y", "mcp-remote", "http://localhost:8765/v1/mcp"]
    }
  }
}
```

### Direct JSON-RPC 2.0 over HTTP (curl)

#### 1. List Available Tools
```bash
curl -s -X POST http://localhost:8765/v1/mcp \
  -H "Content-Type: application/json" \
  -d '{
    "jsonrpc": "2.0",
    "id": 1,
    "method": "tools/list",
    "params": {}
  }' | jq .
```

#### 2. Call `search_messages` Tool
```bash
curl -s -X POST http://localhost:8765/v1/mcp \
  -H "Content-Type: application/json" \
  -d '{
    "jsonrpc": "2.0",
    "id": 2,
    "method": "tools/call",
    "params": {
      "name": "search_messages",
      "arguments": {
        "query": "invoice from:Alice after:2024-01-01",
        "limit": 5
      }
    }
  }' | jq .
```

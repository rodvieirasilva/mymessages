# Adapter Specification & Guide

`mymessages` is designed to be completely decoupled from any single chat protocol. Ingestion is handled by adapters implementing the `SourceAdapter` trait.

---

## 1. The `SourceAdapter` Interface

Every messaging platform adapter converts raw incoming events or files into normalized `CanonicalMessage` objects:

```rust
use async_trait::async_trait;
use serde_json::Value;
use anyhow::Result;

#[async_trait]
pub trait SourceAdapter: Send + Sync {
    /// Unique identifier for this source (e.g. "whatsapp", "telegram", "signal")
    fn source_id(&self) -> &'static str;

    /// Parse a live webhook payload into a canonical message (if applicable)
    async fn parse_webhook(&self, payload: &Value) -> Result<Option<CanonicalMessage>>;
}
```

---

## 2. Evolution API Adapter (WhatsApp)

Evolution API runs as a companion service connecting to WhatsApp via the Baileys WebSocket protocol.

### Ingestion Flow
1. Evolution API sends an HTTP `POST` request to `http://mymessages:8765/api/v1/webhook/evolution`.
2. The payload contains `event: "messages.upsert"`.
3. The adapter extracts:
   - **Message ID**: `data.key.id`
   - **Conversation JID**: `data.key.remoteJid` (e.g., `5511999998888@s.whatsapp.net` or `120363024@g.us`)
   - **Sender Info**: `data.pushName`, phone number parsed from JID, or group participant JID `data.key.participant`.
   - **Timestamp**: `data.messageTimestamp`
   - **Direction**: `data.key.fromMe`
   - **Message Content**:
     - Standard text: `data.message.conversation` or `data.message.extendedTextMessage.text`
     - Image: `data.message.imageMessage` (caption, mimetype, base64)
     - Audio / Voice Note: `data.message.audioMessage` (mimetype, duration, base64)
     - Video: `data.message.videoMessage` (caption, mimetype, base64)
     - Document / PDF: `data.message.documentMessage` (fileName, mimetype, base64)
     - Sticker: `data.message.stickerMessage` (mimetype, base64)
4. Base64 media data is decoded into raw bytes (`Vec<u8>`) and packaged as `CanonicalAttachment`.
5. The pipeline computes the content hash and persists to Maildir and SQLite.

---

## 3. WAHA Adapter (WhatsApp HTTP API)

WAHA (`devlikeapro/waha`) provides another self-hosted WhatsApp HTTP engine (supporting WEBJS, NOWEB, and GOWS engines).

### Ingestion Flow
1. WAHA dispatches `POST /v1/webhook/waha` with event `message` or `message.any`.
2. The payload structure:
   - **`id`**: Unique message ID (e.g. `false_5511999998888@c.us_3EBA...`).
   - **`from` / `to`**: JIDs (`phone@c.us` or group `id@g.us`).
   - **`fromMe`**: Direction flag.
   - **`hasMedia` & `media`**: Extracted MIME type, filename, and Base64 content decoded into `CanonicalAttachment`.
3. Ingested through `StoragePipeline` into Maildir and SQLite FTS5.

---

## 4. Waxum Adapter (WhatsApp REST API gateway)

[Waxum](https://waxum.imtaqin.id) is a Rust multi-session WhatsApp gateway (`Authorization: Bearer <token>`, every route under `/api/v1`). It runs on the homelab phone and pushes events to webhooks; `mymessages` also pulls recent history from it.

### Ingestion Flow
1. Waxum `POST`s to `/v1/webhook/waxum` with `{"session_id", "event": "message", "timestamp", "offline", "data": {...}}`.
2. The adapter maps `data`:
   - **Message ID**: `data.message_id`
   - **Chat**: `data.chat` (`...@s.whatsapp.net` person, `...@g.us` group)
   - **Sender**: `data.from` / `data.sender_jid` + `data.from_phone` + `data.push_name`
   - **Timestamp**: `data.timestamp` (or `data.msg_timestamp` `YYYY-MM-DD HH:MM:SS` UTC)
   - **Direction**: `data.is_from_me` (history rows use `direction: "in" | "out"`)
   - **Content**: `data.text`, `data.caption`, and `data.media` (a download pointer: `direct_path`, `media_key`, `file_sha256`, `file_enc_sha256`, `file_length`, `media_type`, `mimetype`)
3. When `download_media = true`, `mymessages` calls `POST /api/v1/sessions/{session_id}/media/download` with the pointer and stores the decrypted bytes under the session's `media_dir` (indexed as `external_path`, streamed back by `GET /v1/attachments/{id}`). `media_dir` is configured per session and should live inside that session's phone backup tree (e.g. `.../phone/<account>/waxum`) so live media sits next to UBack data and the same file is never stored twice - every configured dir is automatically an allowed media root.
4. `status@broadcast` (and anything in `ignored_chats`) is skipped.

### History Sync (pull)
`[adapters.waxum.history]` walks `GET /api/v1/sessions/{id}/messages` page by page (newest first) using a per-session cursor stored in the `sync_checkpoints` table, stopping at `days` old or the previous cursor. Sessions can be limited with `accounts`. Webhook and history overlap is deduplicated by message id.

**Cursors and the safe margin.** `sync_checkpoints` is keyed by `(adapter, scope)`: waxum keeps one cursor per session, telegram one per chat plus one for the event log (`<chat>:events`). A pass only commits its cursor after every message in it was processed, and `history.overlap` (default `20`) re-reads that many messages *behind* the cursor on the next pass. Re-reading is free: messages already captured are skipped by id/hash before any media download, so a message indexed just before a crash or a failed cursor write is picked up again instead of being lost. If a message in that window still fails to process, the cursor is committed just before it (never past it), so the next pass retries it.

### Multiple sessions, multiple destinations
Waxum hosts several sessions (several phones/numbers). Each session can be routed independently:

```toml
[adapters.waxum.sessions.bob]
account = "phone_a"                # vault account override
media_dir = "./data/media/bob"     # per-session media destination (required per session)
enabled = true

[adapters.waxum.sessions.second_phone]
account = "second_account"
media_dir = "./data/media/second_phone"
enabled = false                       # skip this session entirely
```

The effective account is: session override → `[accounts.identities]` (session name or phone) → session id.

WhatsApp sometimes addresses a *person* by LID instead of their phone number. Map each LID to the phone once and its messages are filed into the person's phone-number conversation:

```toml
[adapters.waxum.lid_phone_map]
"136305098883231@lid" = "5511888880000"
```

`mymessages merge-chat <from-conversation-id> <to-conversation-id>` merges a chat that was already split this way. There is no adapter-wide media dir: each session declares its own destination (falling back to `<data_dir>/media/waxum`), and every configured dir is an allowed media root so attachments stream correctly from all of them.

### Webhook Registration
With `register_webhook = true` and `webhook_base_url` set, the server ensures every waxum session has a webhook pointing at `<webhook_base_url><webhook_path>` on startup. Set `webhook_secret_env` (or the literal `webhook_secret`) to have deliveries HMAC-signed (`X-Webhook-Timestamp` + `X-Webhook-Signature: sha256=<hex>`); the adapter verifies it when configured.

> **Public URL required:** waxum's SSRF guard (like telegram-mcp's) refuses webhook targets that resolve to private/LAN addresses, so `webhook_base_url` must be a publicly routable `http(s)` URL (e.g. a Tailscale Funnel or Cloudflare Tunnel hostname). Without one, registration logs a warning and history sync remains the working ingestion path.

---

## 5. Telegram Adapter (telegram-mcp)

[telegram-mcp](https://github.com/chigwell/telegram-mcp) exposes a Telegram account/bot as MCP tools over Streamable HTTP (`http://telegram.home.arpa/mcp`, bearer token). `mymessages` speaks JSON-RPC 2.0 to it.

### Ingestion Flow
- **Push**: telegram-mcp's Events protocol can deliver message events to `/v1/webhook/telegram`. It only accepts **public HTTPS** callbacks, so on a LAN `https` URL the subscription is skipped and history sync is used instead. Push events carry ids only; a content-bearing payload (`text`/`media`/`sender_name`) is indexed, an id-only stub is ignored so the richer history pull is not blocked.
- **Pull**: `[adapters.telegram.history]` calls `get_messages_after {chat_id, after_id, limit}` per chat (cursor in `sync_checkpoints`), parses the JSON records (`id`, `date`, `sender`, `text`, `media`, `out`, `reply_to`...), optionally downloads media via `download_media` (only the signed URL is fetchable remotely), and ingests with `source = "telegram"`.
- Chats come from `history.chats`; when empty, already-indexed Telegram conversations are refreshed (bots cannot list dialogs).

---

## 6. UBack Adapter (WhatsApp Media & `.crypt15` Backups)

`mymessages` natively supports the [UBack](https://github.com/rodvieirasilva/uback) Android backup layout for **SMS** (`snapshots/sms/`), **WhatsApp** (`whatsapp/`), **WhatsApp Business** (`whatsapp-business/`), and **Telegram** (`telegram/deltas/`, JSON exports, and media) across multiple device/account folders — **with zero media duplication**.

### Expected Directory Layout
```text
<backup_root>/
  <account_name>/
    whatsapp/                         # or whatsapp-business/
      deltas/<YYYY>/<MM>/msgstore_delta_YYYYMMDD_<from>_<to>.db  (UBack Option 1A incremental deltas)
      databases/<YYYY>/<MM>/msgstore.db.crypt15                  (or plaintext msgstore.db)
      backups/<YYYY>/<MM>/wa.db.crypt15                          (optional contacts DB)
      received/
        images/<YYYY>/<MM>/...
        videos/<YYYY>/<MM>/...
        audios/<YYYY>/<MM>/...
        documents/<YYYY>/<MM>/...
      sent/
        images/<YYYY>/<MM>/...
        videos/<YYYY>/<MM>/...
        audios/<YYYY>/<MM>/...
        documents/<YYYY>/<MM>/...
    snapshots/
      sms/<YYYY>/<MM>/sms_YYYYMMDD.json   (UBack SMS snapshots, indexed as source "sms")
```

- **Incremental SQLite Deltas (`deltas/`)**: UBack Option 1A decrypts on-phone using `WHATSAPP_64DIGI_<account>` and uploads append-only SQLite deltas (`msgstore_delta_*.db`). `mymessages` reads **all** delta `.db` files chronologically so messages deleted later on the phone remain permanently searchable in the vault.
- **Encrypted Snapshots (`databases/` & `backups/`)**: If full `.crypt15` databases are present, `mymessages` decrypts them natively in Rust using `WHATSAPP_64DIGI_<account>`.

### Extra WhatsApp data (full `msgstore.db`)

Every delta `.db` and the full `msgstore.db` (decrypted with the account key) are read for the optional tables, merged into each message's metadata (the full database wins when both have a row):

- quoted-message links -> `reply_to_id`
- `starred`, `edited`/`edited_at`, `revoked`
- `reactions` (sender, emoji, timestamp)
- `poll_options` (option + vote totals)
- `call` (result, duration, video)
- `system_action` (group/participant events)

The same extras are re-applied automatically after every scan to messages of the last `metadata_backfill_days` (default 30, `0` disables) that are missing them - a late delta or an expired media retry heals already indexed rows without a manual command. They are indexed like any metadata, so you can search `meta.starred:true`, `meta.reactions:*`, `meta.revoked:true`, `meta.call.duration:>0`, etc. Receipts are intentionally not imported (millions of volatile rows with no durable value).

### Scheduled maintenance

`[maintenance]` keeps the vault self-healing while the server runs:

```toml
[maintenance]
metadata_backfill_hours = 24   # 0 disables
metadata_backfill_days = 30    # 0 = whole history (slow; may block the API)
repair_lid_chats_hours = 168
```

Every N hours a background pass re-reads the account's full msgstore and deltas,
re-applies quotes/reactions/edits to messages in the window, and periodically merges
LID-split conversations into their phone chat.

### Telegram

The UBack Telegram delta database contains only `chats`, `messages` and `users` - no reactions, polls or call logs - so nothing extra is imported from it. Live telegram-mcp records already keep their full JSON as metadata when pulled, so fields like polls or reactions are searchable if the server returns them.

### Credentials & `.crypt15` Decryption Keys
For each account's end-to-end encrypted `.crypt15` database, provide its 64-digit hex backup key via environment variable or a local gitignored credentials file (default `~/.credentials` or `MYMESSAGES_CREDENTIALS_FILE`):

```bash
WHATSAPP_64DIGI_<account_name>=<64-character-hex-key>
```

- Keys are resolved automatically per account (exact or case-insensitive match).
- Decrypted databases are read from a temporary file that is immediately deleted after indexing.
- Media attachments are referenced via `external_path` (`X-Attachment-External-Path` in Maildir `.eml` and `attachments.external_path` in SQLite) and streamed directly from `<backup_root>` via `GET /v1/attachments/{id}` with strict root-containment path validation — **no media files are copied or duplicated**.

### Running UBack Ingestion
```bash
mymessages adapter run uback --path /path/to/uback/phone-backups --credentials ~/.credentials
```

---

## 7. Future Adapters

Because all platform specifics stop at the adapter level, adding new platforms is straightforward:

| Adapter | Source ID | Input Format | Ingestion Method |
| :--- | :--- | :--- | :--- |
| **Signal** | `signal` | `signal-backup-decode` output | Batch CLI import |
| **Discord** | `discord` | Discord Bot Gateway / Webhook | Live Webhook or Export |
| **SMS** | `sms` | SMS Backup & Restore XML | Batch CLI import |

### Account Identity Equivalence

Different upstream services name the same human differently (`bob` waxum session, `sfvs` telegram account, `phone_a` phone backup). Map them once in `[accounts.identities]`:

```toml
[accounts.identities.bob]
account = "phone_a"   # canonical vault account id
phone = "5511999990000"    # matched against JIDs/LIDs/phone fields

[accounts.identities.sfvs]
account = "phone_a"
phone = "5511999990000"
```

All adapters resolve the upstream session name (and phone, when the payload carries one) through this map before indexing, so the Web UI account switcher and cross-account search group the same person together.

---

### Cross-Host / Docker Path Remapping (`external_media_path_mappings`)

By default, UBack indexes media attachments by storing their original filesystem path in `attachments.external_path` (zero-duplication).

If you **index on one machine** (e.g., your workstation) and **serve the same SQLite database from another environment** (e.g., a Docker container) where the media folder is mounted at a different path, configure `[external_media_path_mappings]` in `mymessages.toml`:

```toml
[external_media_path_mappings]
"/home/user/NAS/phone" = "/data/phone"
```

When `/v1/attachments/{id}` serves an attachment, `mymessages` rewrites the indexed prefix (`/home/user/NAS/phone/...` → `/data/phone/...`) and automatically allows the mapped target directory as a valid media root.

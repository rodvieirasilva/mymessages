export interface AccountSummary {
  id: string;
  name: string;
  alias?: string | null;
  display_name?: string;
  sources: string[];
  message_count: number;
  chat_count: number;
}

export interface AccountTreeNode {
  id: string;
  node_type: 'group' | 'account' | string;
  label: string;
  account_id?: string | null;
  message_count: number;
  chat_count: number;
  children: AccountTreeNode[];
}

export interface AttachmentInfo {
  id: string;
  filename: string | null;
  mimetype: string;
  file_size: number;
  media_type: string;
  duration_seconds?: number | null;
}

export interface ReplyPreview {
  id: string;
  sender_name?: string;
  body?: string;
}

export interface ReactionInfo {
  reaction: string;
  sender?: string;
  sender_name?: string;
  timestamp?: number;
}

export interface SearchResult {
  id: string;
  source: string;
  account: string;
  conversation_id: string;
  conversation_name: string | null;
  sender_id?: string | null;
  sender_name: string | null;
  timestamp: number;
  body: string | null;
  eml_path: string;
  has_attachments: boolean;
  is_from_me: boolean;
  snippet: string | null;
  attachments: AttachmentInfo[];
  reactions?: ReactionInfo[];
  reply_to?: ReplyPreview;
  view_once?: boolean;
}

export interface ChatSummary {
  id: string;
  source_id: string;
  account_id: string;
  remote_id: string;
  name: string | null;
  is_group: boolean;
  message_count: number;
  last_message: string | null;
  last_timestamp: number | null;
}

export type SearchMode = 'keyword' | 'hybrid' | 'semantic';

export interface SearchFilters {
  query: string;
  source?: string;
  account?: string;
  chat_id?: string;
  sender_id?: string;
  has_media?: boolean;
  media_type?: string;
  is_from_me?: boolean;
  mode?: SearchMode;
  /** Inclusive lower bound (`YYYY-MM-DD`). */
  from_date?: string;
  /** Inclusive upper bound (`YYYY-MM-DD` includes the whole day). */
  to_date?: string;
}

export interface HealthStatus {
  status: 'ok' | 'loading' | string;
  phase?: string;
  elapsed_ms?: number;
  message?: string;
  version?: string;
  build_time?: string;
  commit?: string;
}

export interface ChatFacetBucket {
  id: string;
  name: string | null;
  count: number;
}

export interface SenderFacetBucket {
  id: string;
  name: string | null;
  remote_id: string;
  count: number;
}

export interface ValueFacetBucket {
  value: string;
  count: number;
}

export interface SearchFacets {
  total_matches: number;
  chats: ChatFacetBucket[];
  senders: SenderFacetBucket[];
  sources: ValueFacetBucket[];
  media_types: ValueFacetBucket[];
  directions: { sent: number; received: number };
}

export interface PersonSummary {
  id: string;
  display_name: string | null;
  remote_id: string;
  total_messages: number;
  chat_count: number;
}

export interface PersonProfile extends PersonSummary {
  first_seen: number | null;
  last_seen: number | null;
  sources: string[];
  chats?: PersonChatStat[];
}

export interface PersonChatStat {
  chat_id: string;
  chat_name: string | null;
  source: string;
  message_count: number;
  last_message_at: number;
}

export interface GlobalSearchResponse {
  messages: SearchResult[];
  chats: ChatSummary[];
  people: PersonSummary[];
  facets?: SearchFacets;
}

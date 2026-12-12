/**
 * English message catalog - the source of truth for every user-facing string.
 *
 * Keys are flat and grouped by area (`nav.*`, `header.*`, `facets.*`, ...).
 * Other locales (e.g. `pt.ts`) mirror these keys; `en` is the fallback.
 * Use `{name}` placeholders for interpolation.
 */
export const en = {
  // Shell / navigation
  'app.name': 'mymessages',
  'nav.home': 'Home',
  'nav.projects': 'Projects',
  'nav.posts': 'Posts',
  'nav.resume': 'Resume',
  'nav.about': 'About',
  'nav.menu': 'Open navigation menu',
  'nav.primary': 'Primary navigation',
  'nav.closeMenu': 'Close navigation menu',
  'nav.openapi': 'OpenAPI / Swagger UI',
  'nav.runUpdate': 'Run: mymessages update',
  'nav.skipToContent': 'Skip to main content',
  'page.messages': 'Messages',
  'page.chats': 'Chats',
  'page.people': 'People',
  'page.globalSearch': 'Global Search',
  'page.embeddings': 'Embeddings',

  // Header / search
  'header.searchPlaceholder': 'Search people, chats, messages (/)...',
  'header.search': 'Search',
  'header.clearSearch': 'Clear search',
  'header.toggleTheme': 'Toggle theme',
  'header.versionBadge': 'View {version} on GitHub Releases',
  'header.updateAvailable': 'Update available: v{version} - run \'mymessages update\'',

  // Facet bar / date filter
  'facets.account': 'Account',
  'facets.source': 'Source',
  'facets.media': 'Media',
  'facets.direction': 'Dir',
  'facets.date': 'Date',
  'facets.all': 'All',
  'facets.any': 'Any',
  'facets.received': 'Received',
  'facets.sent': 'Sent',
  'facets.source.whatsapp': 'WhatsApp',
  'facets.source.telegram': 'Telegram',
  'facets.source.sms': 'SMS',
  'facets.source.folder': 'Folder',
  'facets.media.image': 'Image',
  'facets.media.video': 'Video',
  'facets.media.audio': 'Audio',
  'facets.media.document': 'Doc',
  'date.today': 'Today',
  'date.last7': '7d',
  'date.last30': '30d',
  'date.from': 'From date',
  'date.to': 'To date',
  'date.clear': 'Clear date filter',

  // Query examples dialog
  'examples.button': 'Query examples',
  'examples.title': 'Query examples',
  'examples.close': 'Close query examples',
  'examples.enterKey': 'Enter',
  'examples.introBefore':
    'Click an example to put it in the search box (it opens in search). ',
  'examples.introMiddle': 'In the search box, ',
  'examples.introAfter': ' runs the query; combine filters with spaces.',
  'examples.dates': 'Dates',
  'examples.datesHint':
    'after:/before: accept YYYY-MM-DD (or a unix timestamp). Combine both for a range.',
  'examples.people': 'People & chats',
  'examples.media': 'Media & direction',
  'examples.accounts': 'Source & account',


  // Shared
  'common.all': 'All',
  'common.messages': 'Messages',
  'common.chats': 'Chats',
  'common.people': 'People',
  'common.info': 'Info',
  'common.unknown': 'Unknown',

  // Search page
  'search.title': 'Global Search',
  'search.resultsFor': 'Results for "{query}"',
  'search.subtitle': 'Search messages, chats, and people',
  'search.categories': 'Search result categories',
  'search.mode.keyword': 'Keyword',
  'search.mode.hybrid': 'Hybrid',
  'search.mode.semantic': 'Semantic',
  'search.modeAria': 'Search mode',
  'search.prompt.title': 'Search across your vault',
  'search.prompt.subtitle': 'Enter keywords in the top search bar (press /), or pick Keyword, Hybrid, or Semantic mode.',
  'search.loading': 'Searching across people, chats, and messages...',
  'search.failed': 'Global search failed.',
  'search.empty.title': 'No matching results',
  'search.empty.subtitle': 'Try another keyword or clear active filters.',

  // Active filters
  'filters.inChat': 'In chat: {name}',
  'filters.from': 'From: {name}',
  'filters.source': 'Source: {source}',
  'filters.sentOnly': 'Sent only',
  'filters.receivedOnly': 'Received only',
  'filters.date': 'Date: {range}',
  'filters.clear': 'Clear filters',

  // Chat thread
  'chat.back': 'Back to chats',
  'chat.fallbackTitle': 'Chat {id}',
  'chat.loading': 'Loading messages...',
  'chat.failed': 'Failed to load messages.',

  // Dashboard
  'dashboard.title': 'Vault Dashboard',
  'dashboard.computing': 'Computing vault analytics...',
  'dashboard.failed': 'Failed to load vault statistics.',
  'dashboard.scanning': 'Scanning files...',

  // People
  'people.loadMore': 'Load more contacts',
  'people.back': 'Back to people list',
  'people.loadingChats': 'Loading chats...',

  // Embeddings
  'embeddings.title': 'Embeddings',
  'embeddings.filterSource': 'Filter source',
  'embeddings.allSources': 'All sources',
  'embeddings.sampleSize': 'Sample size',
  'embeddings.computing': 'Computing 2D PCA projection...',
  'embeddings.empty.title': 'No embeddings indexed yet.',
  'embeddings.empty.subtitle': 'Enable [search.vector] in mymessages.toml to build semantic embeddings.',
  'embeddings.openConversation': 'Open conversation {id}',

  // Account switcher & boot gate
  'accounts.all': 'All Accounts',
  'accounts.expand': 'Expand {label}',
  'accounts.collapse': 'Collapse {label}',
  'boot.checkService': 'Check that the mymessages service is running and reachable.',
  'boot.failedAccounts': 'Failed to load vault accounts from the server.',
  'boot.loadingAccounts': 'Loading accounts...',

  // Messages / chat list
  'messages.title': 'Messages',
  'messages.filteredSubtitle': 'Filtered search results',
  'messages.recentSubtitle': 'Recent messages across vault',
  'messages.searching': 'Searching vault...',
  'messages.loadingRecent': 'Loading recent messages...',
  'messages.searchFailed': 'Search failed.',
  'messages.emptyFiltered': 'No messages matched your search criteria.',
  'messages.emptyVault': 'No messages stored in this vault yet.',
  'messages.loadMore': 'Load more messages',
  'messages.loadingMore': 'Loading more...',
  'chats.header': 'Conversations {count}',
  'chats.close': 'Close conversations',
  'chats.filterPlaceholder': 'Filter chats (e.g. alice*)...',
  'chats.clearFilter': 'Clear chat filter',
  'chats.failed': 'Failed to load conversations.',
  'chats.retry': 'Retry',
  'chats.empty': 'No conversations found.',
  'chats.loadMore': 'Load more chats',
  'chats.loadingMore': 'Loading more...',

  // States
  'states.loading': 'Loading...',
  'states.retry': 'Retry',

  // Sender / message card
  'message.me': 'Me',
  'message.unknown': 'Unknown',
} as const;

export type MessageKey = keyof typeof en;

export interface QueryExample {
  query: string;
  label: string;
}

export interface QueryExampleGroup {
  title: string;
  hint?: string;
  examples: QueryExample[];
}

/** Clickable examples shown by the query-examples dialog. */
export const queryExamples: QueryExampleGroup[] = [
  {
    title: 'Dates',
    hint: 'after:/before: accept YYYY-MM-DD (or a unix timestamp). Combine both for a range.',
    examples: [
      { query: 'after:2026-01-01', label: 'since Jan 1, 2026' },
      { query: 'before:2026-06-30', label: 'before Jun 30, 2026' },
      { query: 'after:2026-11-01 before:2026-12-01', label: 'November 2026' },
      { query: 'after:2026-12-01 invoice', label: 'text + date together' },
    ],
  },
  {
    title: 'People & chats',
    examples: [
      { query: 'from:Carolina', label: 'from one person' },
      { query: 'chat:5511999999999@s.whatsapp.net', label: 'one chat (JID or id)' },
    ],
  },
  {
    title: 'Media & direction',
    examples: [
      { query: 'type:image', label: 'images only' },
      { query: 'has:media', label: 'anything with an attachment' },
      { query: 'type:document invoice', label: 'documents mentioning invoice' },
      { query: 'is:outgoing', label: 'sent by you' },
      { query: 'is:incoming', label: 'received' },
    ],
  },
  {
    title: 'Source & account',
    examples: [
      { query: 'source:telegram', label: 'Telegram only' },
      { query: 'account:phone_a', label: 'one account' },
    ],
  },
];

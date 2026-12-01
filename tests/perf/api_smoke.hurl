# Comprehensive anonymized Hurl API smoke & performance diagnostic suite.
# Covers all core read endpoints, pagination, embeddings projection, and Prometheus metrics.
# Zero hardcoded chat, person, or account names.
#
# Usage:
#   hurl --test --variable base_url=http://192.168.15.18:8765 tests/perf/api_smoke.hurl

# 1. Health check
GET {{base_url}}/v1/health
HTTP 200
[Asserts]
jsonpath "$.status" == "ok"
header "server-timing" exists

# 2. Single-call BFF Bootstrap + accounts/tree + fields + ingestion
GET {{base_url}}/v1/bootstrap
HTTP 200
[Asserts]
jsonpath "$.status" == "ok"
jsonpath "$.accounts" isCollection
jsonpath "$.tree" isCollection
header "server-timing" exists

GET {{base_url}}/v1/accounts/tree
HTTP 200
[Asserts]
jsonpath "$" isCollection

GET {{base_url}}/v1/fields
HTTP 200

GET {{base_url}}/v1/ingestion/status
HTTP 200
[Asserts]
jsonpath "$.phase" isString

# 3. Fast paginated chats (page 1 & page 2)
GET {{base_url}}/v1/chats?limit=50&offset=0&include_last_message=false
HTTP 200
[Asserts]
header "x-total-count" exists
header "server-timing" exists
jsonpath "$" isCollection

GET {{base_url}}/v1/chats?limit=50&offset=50&include_last_message=false
HTTP 200
[Asserts]
header "x-total-count" exists
jsonpath "$" isCollection

# 4. Paginated people list (page 1 & page 2 sorted by name)
GET {{base_url}}/v1/people?limit=50&offset=0
HTTP 200
[Asserts]
header "x-total-count" exists
header "server-timing" exists
jsonpath "$" isCollection

GET {{base_url}}/v1/people?limit=50&offset=50&sort=name
HTTP 200
[Asserts]
header "x-total-count" exists
jsonpath "$" isCollection

# 5. Search (recent messages pagination, FTS5, facets, and unified global search with mode)
GET {{base_url}}/v1/search?limit=50&offset=0
HTTP 200
[Asserts]
jsonpath "$" isCollection
header "server-timing" exists

GET {{base_url}}/v1/search?limit=50&offset=50
HTTP 200
[Asserts]
jsonpath "$" isCollection

GET {{base_url}}/v1/search?query=ok&limit=30&offset=0&mode=keyword&fts_candidate_limit=250&context_messages=1
HTTP 200
[Asserts]
jsonpath "$" isCollection
header "server-timing" exists

GET {{base_url}}/v1/search/facets?query=ok
HTTP 200
[Asserts]
jsonpath "$.total_matches" isInteger

GET {{base_url}}/v1/search/global?query=ok&limit=8&mode=keyword&include_facets=true
HTTP 200
[Asserts]
jsonpath "$.messages" isCollection
jsonpath "$.chats" isCollection
jsonpath "$.people" isCollection
header "server-timing" exists

# 6. Dashboard stats (with inline monthly activity) & standalone activity
GET {{base_url}}/v1/stats?include_activity=true&activity_limit=12
HTTP 200
[Asserts]
jsonpath "$.total_messages" isInteger
jsonpath "$.monthly_activity" isCollection
header "server-timing" exists

GET {{base_url}}/v1/stats/activity?limit=12
HTTP 200
[Asserts]
jsonpath "$" isCollection

# 7. Embeddings 2D PCA projection (200 when vector search enabled, 400 when disabled)
GET {{base_url}}/v1/embeddings/projection?limit=50
HTTP *
[Asserts]
status < 500

# 8. Prometheus metrics exposition
GET {{base_url}}/metrics
HTTP 200
[Asserts]
body contains "mymessages_http_requests_total"
body contains "mymessages_http_request_duration_seconds_bucket"

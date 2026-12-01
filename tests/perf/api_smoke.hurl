# Anonymized, positional Hurl API smoke & performance diagnostic suite.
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

# 2. Single-call BFF Bootstrap
GET {{base_url}}/v1/bootstrap
HTTP 200
[Asserts]
jsonpath "$.status" == "ok"
jsonpath "$.accounts" isCollection
jsonpath "$.tree" isCollection
header "server-timing" exists

# 3. Fast paginated chats (capture 1st chat ID dynamically if present)
GET {{base_url}}/v1/chats?limit=50&offset=0&include_last_message=false
HTTP 200
[Asserts]
header "x-total-count" exists
header "server-timing" exists
jsonpath "$" isCollection

# 4. Paginated people list
GET {{base_url}}/v1/people?limit=50&offset=0
HTTP 200
[Asserts]
header "x-total-count" exists
header "server-timing" exists
jsonpath "$" isCollection

# 5. Unified global search with inline facets
GET {{base_url}}/v1/search/global?query=ok&limit=8&include_facets=true
HTTP 200
[Asserts]
jsonpath "$.messages" isCollection
jsonpath "$.chats" isCollection
jsonpath "$.people" isCollection
header "server-timing" exists

# 6. Dashboard stats with inline monthly activity
GET {{base_url}}/v1/stats?include_activity=true&activity_limit=12
HTTP 200
[Asserts]
jsonpath "$.total_messages" isInteger
jsonpath "$.monthly_activity" isCollection
header "server-timing" exists

# 7. Prometheus metrics exposition
GET {{base_url}}/metrics
HTTP 200
[Asserts]
body contains "mymessages_http_requests_total"
body contains "mymessages_http_request_duration_seconds_bucket"

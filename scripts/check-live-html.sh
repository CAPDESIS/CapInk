#!/usr/bin/env bash
# Read-only probe of one HTML page as the edge serves it to a browser.
#
# Cloudflare rewrites proxied HTML (it adds its Web Analytics beacon, which the
# site CSP blocks and the site does not want) unless the response says
# Cache-Control: no-transform. It only does so for requests that ask for HTML,
# so a plain curl would pass without proving anything.
#
# Needs a curl with Brotli (the Linux runners have it): with no-transform the
# edge forwards the Brotli of the origin and does not convert it to gzip.
#
# Usage: check-live-html.sh <url> [expected-status]
set -euo pipefail
url="${1:?usage: check-live-html.sh <url> [expected-status]}"
expected="${2:-200}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fail() {
  echo "ERROR: $url $1" >&2
  exit 1
}

status="$(bash "$(dirname "$0")/live-site-curl.sh" -sS --compressed \
  -A 'Mozilla/5.0 (X11; Linux x86_64)' -H 'Accept: text/html,application/xhtml+xml' \
  -D "$tmp/headers" -o "$tmp/body" -w '%{http_code}' "$url")"

[[ "$status" == "$expected" ]] || fail "answered $status, expected $expected"
grep -Fq '</html>' "$tmp/body" || fail "did not serve a complete HTML document"
if grep -Eq 'cloudflareinsights\.com|data-cf-beacon' "$tmp/body"; then
  fail "carries the injected Cloudflare Web Analytics beacon"
fi
grep -Eiq '^cache-control:.*no-transform' "$tmp/headers" || fail "is served without Cache-Control: no-transform"
grep -Eiq '^content-encoding:[[:space:]]*(br|gzip|zstd)' "$tmp/headers" || fail "is served without compression"
echo "Verified $url: no injected analytics, no-transform, compressed"

#!/bin/sh
set -eu
url=${PAGEX_URL:-${PDF_URL:-http://127.0.0.1:8787}}
output=${1:-sample.pdf}
demo=$(dirname "$0")/../examples/basic.json
test "$(curl --silent --show-error --fail --max-time 10 "$url/health")" = ok
tmp=$(mktemp "$output.XXXXXX")
trap 'rm -f "$tmp"' EXIT
type=$(curl --silent --show-error --fail-with-body --max-time 30 \
    -H 'Content-Type: application/json' --data-binary "@$demo" \
    --output "$tmp" --write-out '%{content_type}' "$url/render")
test "$type" = application/pdf
test "$(head -c 5 "$tmp")" = '%PDF-'
mv "$tmp" "$output"
trap - EXIT
echo "Verified PDF: $output"

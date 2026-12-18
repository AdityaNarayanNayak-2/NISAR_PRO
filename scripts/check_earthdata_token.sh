#!/usr/bin/env bash
# Check the Earthdata token saved for NISAR Pro without ever printing it.
#   1. shape: three parts separated by dots, user and expiry date from its middle part
#   2. NASA profile:   https://urs.earthdata.nasa.gov/api/users/<user>   (200 = accepted, 401 = not accepted)
#   3. a real download: first byte of one NISAR GUNW at ASF          (200/206 = downloads work)
# Usage: scripts/check_earthdata_token.sh [token_file] [download_url]
set -euo pipefail
FILE="${1:-${NISAR_TOKEN_FILE:-$HOME/.config/nisar-pro/earthdata_token}}"
URL="${2:-}"
[ -s "$FILE" ] || { echo "No token in $FILE (empty or missing). Paste the token there, one line, and save."; exit 1; }
# Same cleanup as the gateway: drop spaces, line breaks, quotes and a leading "Bearer".
TOKEN="$(tr -d ' \t\r\n"'"'"'\`' < "$FILE")"
TOKEN="${TOKEN#Bearer}"
IFS=. read -r _ PAYLOAD _ <<< "$TOKEN" || true
[ -n "${PAYLOAD:-}" ] && [ "$(tr -cd . <<< "$TOKEN" | wc -c)" -eq 2 ] || { echo "Shape: NOT a token (needs three parts separated by dots, starting eyJ). Copy it again."; exit 1; }
PAD=$(( (4 - ${#PAYLOAD} % 4) % 4 )); P="$PAYLOAD$(printf '=%.0s' $(seq 1 $PAD) 2>/dev/null)"
JSON="$(tr '_-' '/+' <<< "$P" | base64 -d 2>/dev/null || true)"
USER_ID="$(sed -n 's/.*"uid":"\([^"]*\)".*/\1/p' <<< "$JSON")"
EXP="$(sed -n 's/.*"exp":\([0-9]*\).*/\1/p' <<< "$JSON")"
echo "Shape: ok. User: ${USER_ID:-?}. Expires: $( [ -n "$EXP" ] && date -u -d "@$EXP" +%F || echo '?')$( [ -n "$EXP" ] && [ "$EXP" -lt "$(date +%s)" ] && echo ' (EXPIRED)')"
AUTH="Authorization: Bearer $TOKEN"
code=$(curl -s -o /dev/null -w '%{http_code}' -m 20 -A NISAR-Pro -H @<(echo "$AUTH") "https://urs.earthdata.nasa.gov/api/users/${USER_ID}")
echo "NASA profile check: HTTP $code $( [ "$code" = 200 ] && echo '(accepted)' || ([ "$code" = 401 ] && echo '(NASA does not accept this token)' || echo '(not decisive; the download test below is the real one)'))"
if [ -n "$URL" ]; then
  code=$(curl -s -L -o /dev/null -w '%{http_code}' -m 60 -A NISAR-Pro -r 0-0 -H @<(echo "$AUTH") "$URL")
  echo "ASF download test: HTTP $code $(case $code in 200|206) echo '(downloads work)';; 401) echo '(token refused by ASF)';; 403) echo '(logged in, but not allowed: accept the ASF / NISAR data terms in your Earthdata profile > Applications, or log in once at search.asf.alaska.edu)';; *) echo '';; esac)"
fi

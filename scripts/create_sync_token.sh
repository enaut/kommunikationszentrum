#!/bin/sh
set -eu

: "${SPACETIME_ROOT_DIR:?SPACETIME_ROOT_DIR must point to the installed CLI root}"
: "${SPACETIME_CONFIG_PATH:?SPACETIME_CONFIG_PATH must point to the persistent CLI config}"
SPACETIME_SERVER="${SPACETIME_SERVER:-http://127.0.0.1:3000}"
MODULE_NAME="${MODULE_NAME:-kommunikation}"

TOKEN="$(openssl rand -hex 32)"
TOKEN_HASH="$(printf '%s' "$TOKEN" | b3sum --no-names | awk '{print $1}')"

spacetime --root-dir="$SPACETIME_ROOT_DIR" \
    --config-path "$SPACETIME_CONFIG_PATH" \
    call --server "$SPACETIME_SERVER" \
    --yes \
    "$MODULE_NAME" \
    create_webhook_token \
    "$TOKEN_HASH" \
    "SolaWi demo user sync" \
    '["sync-user"]'

printf '\nSave this token in the SolaWi demo container environment; it will not be shown again:\n%s\n' "$TOKEN"

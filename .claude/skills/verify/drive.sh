#!/usr/bin/env bash
# Run the two-player journey (app/e2e/e2e.mjs) against the stack; screenshots + log go to $EVIDENCE/<timestamp>/.
set -euo pipefail
source "$(dirname "$0")/env.sh"
OUT="$EVIDENCE/$(date +%Y%m%d-%H%M%S)"; mkdir -p "$OUT"
cd "$STATE"   # e2e.mjs reads wallets.json from the cwd
APP_URL="$APP_URL" RPC_URL="$RPC" SHOTS="$OUT" CHROME="$CHROME" node "$REPO/app/e2e/e2e.mjs" 2>&1 | tee "$OUT/run.log"
echo "evidence: $OUT"

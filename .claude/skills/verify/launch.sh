#!/usr/bin/env bash
# Start a fresh local stack: validator + program + seed accounts + setup + funded players + Vite app.
set -euo pipefail
source "$(dirname "$0")/env.sh"
if [ -f "$STATE/pids" ]; then echo "already running (state $STATE); run cleanup.sh first" >&2; exit 1; fi
for p in "$RPC_PORT" "$APP_PORT"; do if lsof -nP -iTCP:"$p" -sTCP:LISTEN >/dev/null 2>&1; then echo "port $p busy; set VERIFY_RPC_PORT/VERIFY_APP_PORT" >&2; exit 1; fi; done
rm -rf "$STATE"; mkdir -p "$STATE"
cd "$STATE"

# Program binary: a local build if present, else the deployed devnet binary.
SO="${VERIFY_SO:-$REPO/target/deploy/monomons.so}"
if [ ! -f "$SO" ]; then SO="$STATE/monomons.so"; solana program dump -u devnet "$PROGRAM_ID" "$SO" >/dev/null; fi
echo "program $PROGRAM_ID from $SO"

# Two burner players with preloaded characters (writes accounts/ and wallets.json here).
node "$REPO/app/e2e/fixtures.mjs" >/dev/null

solana-test-validator --reset --quiet --ledger "$STATE/ledger" --rpc-port "$RPC_PORT" --faucet-port $((RPC_PORT + 1000)) \
  --gossip-port $((RPC_PORT + 2)) --dynamic-port-range $((RPC_PORT + 100))-$((RPC_PORT + 200)) \
  --bpf-program "$PROGRAM_ID" "$SO" --account-dir "$STATE/accounts" >"$STATE/validator.log" 2>&1 &
VPID=$!; echo "validator $VPID" >>"$STATE/pids"
for i in $(seq 60); do kill -0 "$VPID" 2>/dev/null || { grep -m1 panicked "$STATE"/ledger/validator*.log >&2; echo "validator died" >&2; exit 1; }; curl -sf "$RPC" -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getHealth"}' | grep -q ok && break; sleep 1; done

# Admin: initialize, Genesis banner, four enemies, fresh test USDC mint (deployment.json lands in $STATE, not the repo).
solana-keygen new --no-bip39-passphrase --silent -o "$STATE/admin.json" >/dev/null
solana airdrop -u "$RPC" 10 "$STATE/admin.json" >/dev/null
RPC_URL="$RPC" ANCHOR_WALLET="$STATE/admin.json" "$REPO/scripts/devnet/node_modules/.bin/tsx" "$REPO/scripts/devnet/setup.ts" >"$STATE/setup.log"
node "$HERE/fund.mjs" "$RPC" "$STATE"

# App against the local validator.
(cd "$REPO/app" && VITE_RPC_URL="$RPC" exec ./node_modules/.bin/vite --port "$APP_PORT" --strictPort --bypass-lock) >"$STATE/vite.log" 2>&1 &
APID=$!; echo "vite $APID" >>"$STATE/pids"
for i in $(seq 60); do curl -sf "$APP_URL" >/dev/null && break; kill -0 "$APID" 2>/dev/null || { tail -5 "$STATE/vite.log" >&2; echo "vite died" >&2; exit 1; }; sleep 1; done
curl -sf "$APP_URL" >/dev/null || { echo "vite not serving after 60 s" >&2; exit 1; }
echo "ready: app $APP_URL rpc $RPC state $STATE"

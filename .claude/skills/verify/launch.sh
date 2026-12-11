#!/usr/bin/env bash
# Start a fresh local stack: validator with v4 + preloaded hero copies, seed script, Vite app.
set -euo pipefail
source "$(dirname "$0")/env.sh"
if [ -f "$STATE/pids" ]; then echo "already running (state $STATE); run cleanup.sh first" >&2; exit 1; fi
for p in "$RPC_PORT" "$APP_PORT"; do if lsof -nP -iTCP:"$p" -sTCP:LISTEN >/dev/null 2>&1; then echo "port $p busy; set VERIFY_RPC_PORT/VERIFY_APP_PORT" >&2; exit 1; fi; done
rm -rf "$STATE"; mkdir -p "$STATE"
cd "$STATE"

# Program binary: the v4 build (cargo-build-sbf output).
SO="${VERIFY_SO:-$REPO/target/deploy/monomons_v4.so}"
[ -f "$SO" ] || { echo "no $SO; build programs/monomons-v4 first" >&2; exit 1; }
echo "program $PROGRAM_ID from $SO"

# Characters the demo player and the rival own (reveal cannot run on a plain local validator, so they are preloaded).
node "$REPO/scripts/localnet/fixtures-v4.mjs" "$STATE/accounts" >/dev/null

solana-test-validator --reset --quiet --ledger "$STATE/ledger" --rpc-port "$RPC_PORT" --faucet-port $((RPC_PORT + 1000)) \
  --gossip-port $((RPC_PORT + 2)) --dynamic-port-range $((RPC_PORT + 100))-$((RPC_PORT + 200)) \
  --bpf-program "$PROGRAM_ID" "$SO" --account-dir "$STATE/accounts" >"$STATE/validator.log" 2>&1 &
VPID=$!; echo "validator $VPID" >>"$STATE/pids"
for i in $(seq 60); do kill -0 "$VPID" 2>/dev/null || { grep -m1 panicked "$STATE"/ledger/validator*.log >&2; echo "validator died" >&2; exit 1; }; curl -sf "$RPC" -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getHealth"}' | grep -q ok && break; sleep 1; done

# Initialize, heroes, banner 1, registered and funded demo + rival players (also writes app/public/demo-player.json).
node "$REPO/scripts/localnet/seed-v4.mjs" "$RPC" >"$STATE/setup.log" 2>&1 || { tail -5 "$STATE/setup.log" >&2; exit 1; }

# App against the local validator.
(cd "$REPO/app" && VITE_RPC_URL="$RPC" exec ./node_modules/.bin/vite --port "$APP_PORT" --strictPort --bypass-lock) >"$STATE/vite.log" 2>&1 &
APID=$!; echo "vite $APID" >>"$STATE/pids"
for i in $(seq 60); do curl -sf "$APP_URL" >/dev/null && break; kill -0 "$APID" 2>/dev/null || { tail -5 "$STATE/vite.log" >&2; echo "vite died" >&2; exit 1; }; sleep 1; done
curl -sf "$APP_URL" >/dev/null || { echo "vite not serving after 60 s" >&2; exit 1; }
echo "ready: app $APP_URL rpc $RPC state $STATE"

#!/usr/bin/env bash
# Runs setup and the suite against a throwaway local validator that loads the v4 .so.
#   SO=<program .so> (default target/deploy/monomons_v4.so)  PORT=<rpc port, default 9910>  OUT=<file the output is also written to>
# `solana program deploy` fails for this sbpf version, so the program is loaded with --bpf-program. Only the validator started here is killed.
set -euo pipefail
export PATH="$HOME/.local/share/solana/install/active_release/bin:$PATH"
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
SO="${SO:-$ROOT/target/deploy/monomons_v4.so}"
PORT="${PORT:-9910}"
STATE="$(mktemp -d "${TMPDIR:-/tmp}/monomons-suite.XXXXXX")"
export RPC_URL="http://127.0.0.1:$PORT" ANCHOR_WALLET="$STATE/admin.json" NODE_PATH="$HERE/node_modules"
PROGRAM_ID="$(node -e 'console.log(JSON.parse(require("fs").readFileSync(process.argv[1])).address)' "$ROOT/idl/monomons-v4.json")"
for p in $PORT $((PORT + 1)) $((PORT + 2)) $((PORT + 3)); do
  if lsof -nP -iTCP:"$p" -sTCP:LISTEN >/dev/null; then echo "port $p is in use; set PORT" >&2; exit 1; fi
done
solana-test-validator --reset --quiet --ledger "$STATE/ledger" --rpc-port "$PORT" --faucet-port $((PORT + 2)) --gossip-port $((PORT + 3)) \
  --dynamic-port-range $((PORT + 10))-$((PORT + 60)) --bind-address 127.0.0.1 --bpf-program "$PROGRAM_ID" "$SO" >"$STATE/validator.log" 2>&1 &
VPID=$!
trap 'kill $VPID 2>/dev/null || true; wait $VPID 2>/dev/null || true; rm -rf "$STATE"' EXIT
for _ in $(seq 90); do
  curl -sf "$RPC_URL" -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getHealth"}' | grep -q ok && break
  kill -0 $VPID 2>/dev/null || { cat "$STATE/validator.log" >&2; exit 1; }
  sleep 1
done
solana-keygen new --no-bip39-passphrase --silent -o "$ANCHOR_WALLET" >/dev/null
solana airdrop -u "$RPC_URL" 100 "$ANCHOR_WALLET" >/dev/null
cd "$HERE"
run() { FORCE_COLOR=0 "$HERE/node_modules/.bin/tsx" setup.ts && FORCE_COLOR=0 node --import tsx --test --test-reporter=spec tests/suite.test.ts; }
if [ -n "${OUT:-}" ]; then run 2>&1 | tee "$OUT"; else run; fi

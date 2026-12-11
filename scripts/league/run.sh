#!/usr/bin/env bash
# One command for the bot league: a fresh local validator, seed, policy host build, league, validator stopped.
#   scripts/league/run.sh --bots 20 --games 12 [--minutes 25] [--out report.json]   (args go to league.mjs)
# Needs target/deploy/monomons_v4.so built. LEAGUE_PORT (default 8930) picks the RPC port; gossip, faucet
# and the dynamic range sit at fixed offsets from it. Localnet only: nothing here talks to devnet.
set -euo pipefail
cd "$(dirname "$0")/../.."
export PATH="$HOME/.local/share/solana/install/active_release/bin:$PATH"
PORT=${LEAGUE_PORT:-8930}
RPC="http://127.0.0.1:$PORT"
for p in $PORT $((PORT + 5)) $((PORT + 10)); do
  if lsof -nP -iTCP:"$p" -sTCP:LISTEN >/dev/null; then echo "port $p is in use; set LEAGUE_PORT" >&2; exit 1; fi
done
[ -f target/deploy/monomons_v4.so ] || { echo "build target/deploy/monomons_v4.so first" >&2; exit 1; }
nix shell nixpkgs#rustup -c cargo build --release -p league-policy

PID=$(node -e 'import("./scripts/localnet/v4.mjs").then((m) => console.log(m.idl.address))' 2>/dev/null)
LEDGER=$(mktemp -d)
solana-test-validator --ledger "$LEDGER" --rpc-port "$PORT" --gossip-port $((PORT + 5)) --faucet-port $((PORT + 10)) \
  --dynamic-port-range $((PORT + 9070))-$((PORT + 9110)) --bind-address 127.0.0.1 \
  --bpf-program "$PID" target/deploy/monomons_v4.so --quiet --reset &
VALIDATOR=$!
trap 'rc=$?; kill $VALIDATOR 2>/dev/null; wait $VALIDATOR 2>/dev/null || true; rm -rf "$LEDGER"; exit $rc' EXIT
until curl -sf -X POST -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getHealth"}' "$RPC" | grep -q '"ok"'; do
  kill -0 $VALIDATOR 2>/dev/null || { echo "validator exited" >&2; exit 1; }
  sleep 1
done

node scripts/localnet/seed-v4.mjs "$RPC"
node scripts/league/league.mjs --rpc "$RPC" "$@"

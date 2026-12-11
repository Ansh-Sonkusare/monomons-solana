#!/usr/bin/env bash
# Read-only: is the stack this skill started up and worth driving?
source "$(dirname "$0")/env.sh"
ok=1; say() { printf '%-10s %s\n' "$1" "$2"; }
[ -f "$STATE/pids" ] || { say stack "no $STATE/pids: not launched by verify"; exit 1; }
while read -r name pid; do kill -0 "$pid" 2>/dev/null && say "$name" "pid $pid up" || { say "$name" "pid $pid DEAD"; ok=0; }; done <"$STATE/pids"
curl -sf "$RPC" -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getHealth"}' | grep -q ok && say rpc "$RPC healthy" || { say rpc "$RPC not healthy"; ok=0; }
solana -u "$RPC" account "$PROGRAM_ID" --output json 2>/dev/null | grep -q '"executable": true' && say program "$PROGRAM_ID deployed" || { say program "$PROGRAM_ID missing"; ok=0; }
grep -q "seed-v4\] done" "$STATE/setup.log" 2>/dev/null && say setup "config, heroes, banner, demo players seeded" || { say setup "seed-v4.mjs did not finish (see $STATE/setup.log)"; ok=0; }
curl -sf "$APP_URL" | grep -q '<div id="root"' && say app "$APP_URL serving" || { say app "$APP_URL not serving"; ok=0; }
[ -x "$CHROME" ] && say chrome ok || { say chrome "not found at $CHROME (set CHROME)"; ok=0; }
[ $ok = 1 ] && echo HEALTHY || { echo UNHEALTHY; exit 1; }

import { useApp, NeedWallet } from "../App";
import { createProfile, joinQueue, leaveQueue } from "../arena3";
import { PROVISIONAL_GAMES, TIERS, bucketOf, tierOf, who, type Snapshot } from "../v4";
import { BringPicker, useBring } from "./bring";
import { TitleTag, useEquipped } from "../cosmetics";
import "./ranked.css";

export const TIER_FROM = [0, 925, 1015, 1100, 1180, 1300];
export const Emblem = ({ tier, size = 40 }: { tier: string; size?: number }) => <img className="emblem" src={`/ranks/${tier.toLowerCase()}.png`} width={size} height={size} alt={tier} title={tier} />;
const day = (ts: number) => new Date(ts * 1000).toLocaleDateString(undefined, { month: "short", day: "numeric" });

export default function RankedScreen() {
  const { w, snap, busy, run } = useApp();
  const { title } = useEquipped();
  const bring = useBring(snap ?? ({ mine: [], heroes: new Map() } as unknown as Snapshot));
  if (!snap) return <div className="gx-empty gx">Loading…</div>;
  const { season, profile: p } = snap;
  if (!season) return <div className="gx-empty gx">No season on this chain yet. Run scripts/localnet/seed-v4.mjs.</div>;
  const me = w?.publicKey;
  const now = Date.now() / 1000;
  const daysLeft = Math.max(0, Math.ceil((season.endTs - now) / 86_400));
  const tier = p ? TIERS[p.tierHeld] : null; // held tier: a dip just under a floor keeps it
  const entry = me ? snap.queues.flatMap((q) => q.entries.map((e) => ({ q, e }))).find((x) => x.e.player.equals(me)) : undefined;
  const live = me ? snap.matches.find((m) => m.ranked && m.phase !== "open" && m.players.some((x) => x.equals(me))) : undefined;
  const next = p ? TIER_FROM.find((t) => t > p.rating) : undefined;
  const rows = snap.board;
  const myRank = me ? rows.findIndex((r) => r.player.equals(me)) : -1;

  return (
    <div className="gx rk">
      <div className="rk-cols">
        <section className="gx-panel rk-me" data-ranked-profile>
          <div className="gx-head"><h2>Your rank</h2><span className="rule" /><span className="meta">Season {season.id} · {day(season.startTs)} to {day(season.endTs)} · {daysLeft} days left</span></div>
          {!w ? <NeedWallet /> : !snap.registered ? <div className="gx-empty">Register in Wallet first.</div> : !p ? (
            <>
              <div className="dim">Create your season {season.id} profile to enter the ranked ladder. You start at 1000, and carry half of last season's gain.</div>
              <button className="gx-btn" disabled={busy} onClick={() => run("Create profile", () => createProfile(w, season))}>Create ranked profile</button>
            </>
          ) : (
            <>
              <div className="rk-hero">
                <Emblem tier={tier!} size={96} />
                <div>
                  <div className="rk-tier serif">{tier}</div>
                  <div className="rk-rating"><b className="num" data-rating>{p.rating}</b> <span className="dim">rating · peak {p.peak}</span></div>
                  <div className="dim num">{p.wins}W · {p.losses}L · {p.draws}D · {p.games} games{myRank >= 0 ? ` · #${myRank + 1} on the ladder` : ""}</div>
                  <div className="dim">{p.games < PROVISIONAL_GAMES ? `Provisional: ${PROVISIONAL_GAMES - p.games} more games until your rating settles (K 40, then 20).` : "Established rating."}{next ? ` ${next - p.rating} to the next tier.` : " Top tier."}</div>
                </div>
              </div>
              {live ? (
                <div className="ar-result win">Your ranked match is live. Open the <a href="#Match">Match</a> tab to play it.</div>
              ) : entry ? (
                <div className="rk-queue" data-queued>
                  <span><b>In the queue.</b> Bucket {entry.q.bucket} · {entry.e.bring.length} heroes locked. You are matched with the oldest eligible player of your rating.</span>
                  <button className="gx-btn danger sm" disabled={busy} onClick={() => run("Leave queue", () => leaveQueue(w, snap, entry.q, entry.e))}>Leave queue</button>
                </div>
              ) : (
                <>
                  <BringPicker s={snap} bring={bring} />
                  <button className="gx-btn crimson" disabled={busy || !bring.ok} onClick={() => run("Join queue", async () => { await joinQueue(w, snap, bring.chosen); })}>Join ranked queue (bucket {bucketOf(p.rating)})</button>
                </>
              )}
            </>
          )}
        </section>
        <section className="gx-panel">
          <div className="gx-head"><h2>Tiers</h2><span className="rule" /><span className="meta">Elo, K 40 then 20</span></div>
          <div className="rk-tiers">
            {TIERS.map((t, i) => (
              <div key={t} className={`rk-tier-row${tier === t ? " me" : ""}`}>
                <Emblem tier={t} size={44} /><b>{t}</b><span className="num dim">{TIER_FROM[i]}{i < 5 ? ` to ${TIER_FROM[i + 1] - 1}` : "+"}</span>
              </div>
            ))}
          </div>
          <div className="hint">Ratings above 1,180 lose 25 per idle week after the first. Your tier rises the moment you cross a line and only drops once you are 25 points under it. A repeat opponent within your last 32 games counts as played but moves no rating.</div>
        </section>
      </div>
      <section className="gx-panel" data-ladder>
        <div className="gx-head"><h2>Ladder</h2><span className="rule" /><span className="meta">top {rows.length} of season {season.id}</span></div>
        {rows.length ? (
          <table className="rk-table">
            <thead><tr><th>#</th><th>Player</th><th>Tier</th><th className="r">Rating</th></tr></thead>
            <tbody>
              {rows.slice(0, 25).map((r, i) => {
                const t = tierOf(r.rating), you = !!me && r.player.equals(me);
                return <tr key={r.player.toBase58()} className={you ? "you" : ""} data-you={you}><td className="num">{i + 1}</td><td className="num">{who(snap, r.player)}{you && <TitleTag def={title} />}{you ? " (you)" : ""}</td><td><Emblem tier={t} size={24} /> {t}</td><td className="r num">{r.rating}</td></tr>;
              })}
            </tbody>
          </table>
        ) : <div className="gx-empty">No rated games yet this season. Win the first one.</div>}
      </section>
    </div>
  );
}

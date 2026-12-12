// Choosing a bring (3 to 6 free heroes) and, once a match opens, the team, reserve and ban from it.
import { useState } from "react";
import { HeroArt } from "../HeroCard";
import { cap, heroMeta, rarityClass } from "../heroes";
import { ElementSigil } from "../ui";
import type { Brought, Character, Hero, Snapshot, Stars } from "../v4";
import type { Pick } from "../arena3";

export const COST: Record<Stars, number> = { 3: 1, 4: 2, 5: 3 };
export const COST_CAP = 7;

const starsOf = (s: Snapshot, heroId: number): Stars => s.heroes.get(heroId)?.stars ?? 3;
export const freeHeroes = (s: Snapshot) => s.mine.filter((c) => !c.listed && !c.inBattle);

/** A bring that always holds a valid team: the three best distinct non-3★ heroes plus three distinct 3★ ones, owned copies before loaners. */
export function defaultBring(s: Snapshot): Character[] {
  const best = new Map<number, Character>();
  for (const c of freeHeroes(s)) {
    const cur = best.get(c.heroId);
    if (!cur || c.constellation > cur.constellation || (cur.loaner && !c.loaner)) best.set(c.heroId, c);
  }
  const rank = (c: Character) => starsOf(s, c.heroId) * 10 + c.constellation;
  const all = [...best.values()].sort((a, b) => rank(b) - rank(a));
  return [...all.filter((c) => starsOf(s, c.heroId) > 3).slice(0, 3), ...all.filter((c) => starsOf(s, c.heroId) === 3).slice(0, 3)];
}

export function useBring(s: Snapshot) {
  const [sel, setSel] = useState<string[] | null>(null);
  const free = freeHeroes(s);
  const chosen = sel ? free.filter((c) => sel.includes(c.pk.toBase58())) : defaultBring(s);
  const toggle = (c: Character) => {
    const k = c.pk.toBase58(), cur = chosen.map((x) => x.pk.toBase58());
    setSel(cur.includes(k) ? cur.filter((x) => x !== k) : cur.length < 6 ? [...cur, k] : cur);
  };
  return { chosen, toggle, free, ok: chosen.length >= 3 && chosen.length <= 6 };
}

export function BringPicker({ s, bring }: { s: Snapshot; bring: ReturnType<typeof useBring> }) {
  const [open, setOpen] = useState(false);
  const sorted = [...bring.free].sort((a, b) => starsOf(s, b.heroId) - starsOf(s, a.heroId) || a.heroId - b.heroId);
  return (
    <details className="mt-bringbox" open={open} onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary>
        <span className="ar-label">Bringing {bring.chosen.length} of 3 to 6</span>
        <span className="mt-chosen">{bring.chosen.map((c) => { const h = s.heroes.get(c.heroId); return h && <HeroArt key={c.pk.toBase58()} id={h.id} size={32} stars={h.stars} />; })}</span>
        <span className={`gx-btn sm ${open ? "" : "ghost"}`}>{open ? "Save" : "Change"}</span>
      </summary>
      <div className="dim">You pick your team of 3 once the match opens.</div>
      <div className="mt-bring" role="group" aria-label="Bring">
        {sorted.map((c) => {
          const hero = s.heroes.get(c.heroId);
          const on = bring.chosen.some((x) => x.pk.equals(c.pk));
          return hero && (
            <button key={c.pk.toBase58()} className={`mt-tile ${rarityClass(hero.stars)}`} aria-pressed={on} data-hero={c.heroId} data-loaner={c.loaner} onClick={() => bring.toggle(c)}>
              <HeroArt id={hero.id} size={52} stars={hero.stars} />
              <b>{heroMeta(hero.id).name.split(" ")[0]}</b>
              <span className="mt-meta"><ElementSigil element={hero.element} size={14} />{hero.stars}★{c.constellation > 0 ? ` C${c.constellation}` : ""}{c.loaner ? " · Loaner" : ""}</span>
            </button>
          );
        })}
      </div>
    </details>
  );
}

// ---------- team picks ----------
export type PickDraft = { picks: number[]; reserve: number | null; ban: number | null };
export const emptyDraft: PickDraft = { picks: [], reserve: null, ban: null };

/** Port of `commit::pick_valid` over the brought heroes. */
export function pickValid(bring: { heroId: number; stars: Stars }[], picks: number[], reserve: number | null): boolean {
  if (picks.length !== 3 || (reserve !== null) !== (bring.length > 3)) return false;
  const idx = reserve === null ? picks : [...picks, reserve];
  if (idx.some((i) => i < 0 || i >= bring.length) || new Set(idx).size !== idx.length) return false;
  const ids = idx.map((i) => bring[i].heroId);
  if (new Set(ids).size !== ids.length) return false;
  const stars = picks.map((i) => bring[i].stars);
  return stars.reduce((n, r) => n + COST[r], 0) <= COST_CAP && (reserve === null || bring[reserve].stars <= Math.min(...stars));
}

/** The valid team that sums the highest star and constellation score, the strongest leading. */
export function suggest(bring: { heroId: number; stars: Stars; c: number }[]): { picks: number[]; reserve: number | null } | null {
  let best: { picks: number[]; reserve: number | null; score: number } | null = null;
  const n = bring.length;
  for (let a = 0; a < n; a++) for (let b = 0; b < n; b++) for (let c = 0; c < n; c++) {
    if (a === b || b === c || a === c) continue;
    const picks = [a, b, c].sort((x, y) => bring[y].stars - bring[x].stars || bring[y].c - bring[x].c);
    const rs: (number | null)[] = n > 3 ? bring.map((_, i) => i).filter((i) => !picks.includes(i)) : [null];
    for (const reserve of rs) {
      if (!pickValid(bring, picks, reserve)) continue;
      const score = picks.reduce((t, i) => t + bring[i].stars * 10 + bring[i].c, 0) + (reserve === null ? 0 : bring[reserve].stars);
      if (!best || score > best.score) best = { picks, reserve, score };
    }
  }
  return best && { picks: best.picks, reserve: best.reserve };
}

export function PickPanel({ s, mine, theirs, draft, setDraft, locked, onLock, busy }: {
  s: Snapshot; mine: Brought[]; theirs: Brought[]; draft: PickDraft; setDraft: (d: PickDraft) => void; locked: boolean; onLock: (p: Pick) => void; busy: boolean;
}) {
  const info = mine.map((b) => ({ heroId: b.heroId, stars: starsOf(s, b.heroId), c: b.constellation }));
  const valid = pickValid(info, draft.picks, draft.reserve) && draft.ban !== null;
  const cost = draft.picks.reduce((n, i) => n + COST[info[i].stars], 0);
  const role = (i: number) => (draft.picks.includes(i) ? ["Lead", "Second", "Third"][draft.picks.indexOf(i)] : draft.reserve === i ? "Reserve" : "");
  const toggle = (i: number) => {
    if (draft.picks.includes(i)) setDraft({ ...draft, picks: draft.picks.filter((x) => x !== i) });
    else if (draft.picks.length < 3) setDraft({ ...draft, picks: [...draft.picks, i], reserve: draft.reserve === i ? null : draft.reserve });
  };
  const hint = draft.picks.length < 3 ? `Pick 3 heroes (${draft.picks.length}/3).`
    : cost > COST_CAP ? `Team cost ${cost} is over ${COST_CAP}. A 5★ costs 3, a 4★ 2, a 3★ 1.`
    : new Set(draft.picks.map((i) => info[i].heroId)).size < 3 ? "Each hero may appear once."
    : mine.length > 3 && draft.reserve === null ? "Choose a reserve no rarer than your weakest pick. It replaces a pick your foe bans."
    : !pickValid(info, draft.picks, draft.reserve) ? "The reserve must be no rarer than your weakest pick."
    : draft.ban === null ? "Ban one hero from your foe's bring." : `Team cost ${cost} of ${COST_CAP}. Ready to lock in.`;
  return (
    <section className="gx-panel mt-pick" data-phase="pick">
      <div className="gx-head"><h2>Choose your team</h2><span className="rule" /><span className="meta">3 picks, 1 reserve, 1 ban. Your choice stays hidden until both sides lock in.</span></div>
      <div className="mt-tiles">
        {mine.map((b, i) => {
          const hero = s.heroes.get(b.heroId) as Hero;
          return (
            <div key={b.character.toBase58()} className={`mt-card ${rarityClass(hero.stars)}${draft.picks.includes(i) ? " pick" : ""}${draft.reserve === i ? " reserve" : ""}`} data-hero={b.heroId}>
              <HeroArt id={hero.id} size={64} stars={hero.stars} />
              <b>{heroMeta(hero.id).name.split(" ")[0]}</b>
              <span className="mt-meta"><ElementSigil element={hero.element} size={14} />{hero.stars}★ · cost {COST[hero.stars]}{b.constellation ? ` · C${b.constellation}` : ""}</span>
              <span className="mt-role">{role(i)}</span>
              <div className="mt-btns">
                <button className="gx-btn ghost sm" disabled={locked} aria-pressed={draft.picks.includes(i)} onClick={() => toggle(i)}>Pick</button>
                {mine.length > 3 && <button className="gx-btn ghost sm" disabled={locked || draft.picks.includes(i)} aria-pressed={draft.reserve === i} onClick={() => setDraft({ ...draft, reserve: draft.reserve === i ? null : i })}>Reserve</button>}
              </div>
            </div>
          );
        })}
      </div>
      <div className="ar-label">Ban one of their heroes. If it is on their team, their reserve takes its place.</div>
      <div className="mt-tiles">
        {theirs.map((b) => {
          const hero = s.heroes.get(b.heroId) as Hero;
          return (
            <button key={b.character.toBase58()} className={`mt-tile foe ${rarityClass(hero.stars)}`} aria-pressed={draft.ban === b.heroId} disabled={locked} data-ban={b.heroId} onClick={() => setDraft({ ...draft, ban: draft.ban === b.heroId ? null : b.heroId })}>
              <HeroArt id={hero.id} size={52} stars={hero.stars} />
              <b>{heroMeta(hero.id).name.split(" ")[0]}</b>
              <span className="mt-meta"><ElementSigil element={hero.element} size={14} />{hero.stars}★ {cap(hero.element)}</span>
            </button>
          );
        })}
      </div>
      <div className="mt-lockrow">
        <span className="dim">{locked ? "Locked in. Waiting for your opponent." : hint}</span>
        <button className="gx-btn ghost" disabled={locked || busy} onClick={() => { const sg = suggest(info); if (sg) setDraft({ ...sg, ban: [...theirs].sort((a, b) => starsOf(s, b.heroId) - starsOf(s, a.heroId))[0]?.heroId ?? null }); }}>Suggest team</button>
        <button className="gx-btn crimson" disabled={locked || busy || !valid} onClick={() => onLock({ ban: draft.ban!, picks: draft.picks as Pick["picks"], reserve: draft.reserve })}>Lock in</button>
      </div>
    </section>
  );
}

import { EventParser } from "@coral-xyz/anchor";
import type { PublicKey } from "@solana/web3.js";
import { useEffect, useRef, useState } from "react";
import { connection, explorer } from "../chain";
import { heroMeta } from "../heroes";
import { PDA, program, type Snapshot } from "../v4";

const PAGE = 10;
const SIGS = 200;
type Row = { sig: string; time: number | null; bannerId: number; pay: string; heroes: number[]; five: number; four: number; hard5: number };
type Src = { sig: string; slot: number; time: number | null; bannerPk: PublicKey };
const cache = new Map<string, Row | null>();

/** The player's reveals, read from chain: every reveal transaction touches the player's pity account, and its PullRevealed event carries heroes and pity. */
async function sources(snap: Snapshot, me: PublicKey): Promise<Src[]> {
  const per = await Promise.all(snap.banners.map(async ({ banner }) => {
    const sigs = await connection.getSignaturesForAddress(PDA.pity(banner.pk, me), { limit: SIGS }, "confirmed");
    return sigs.filter((s) => !s.err).map((s): Src => ({ sig: s.signature, slot: s.slot, time: s.blockTime ?? null, bannerPk: banner.pk }));
  }));
  return per.flat().sort((a, b) => b.slot - a.slot);
}

async function decode(s: Src, snap: Snapshot): Promise<Row | null> {
  if (cache.has(s.sig)) return cache.get(s.sig)!;
  const tx = await connection.getTransaction(s.sig, { commitment: "confirmed", maxSupportedTransactionVersion: 0 });
  let row: Row | null = null;
  for (const ev of new EventParser(program.programId, program.coder).parseLogs(tx?.meta?.logMessages ?? [])) {
    if (ev.name.toLowerCase() !== "pullrevealed") continue;
    const d = ev.data as any;
    const view = snap.banners.find((v) => v.banner.pk.equals(s.bannerPk))!;
    const pull = await (program.account as Record<string, any>).pull.fetchNullable(d.pull);
    // ponytail: a pull account that was closed reads as MONO; the event has no currency.
    const pay = pull?.soulbound ? `${view.banner.price * d.heroes.length} Stardust` : `${view.banner.price * d.heroes.length} MONO`;
    row = { sig: s.sig, time: s.time ?? tx?.blockTime ?? null, bannerId: view.banner.id, pay, heroes: d.heroes, five: d.sinceFive, four: d.sinceFour, hard5: view.banner.odds.hard5 };
  }
  cache.set(s.sig, row);
  return row;
}

const when = (t: number | null) => (t ? new Date(t * 1000).toLocaleString([], { dateStyle: "short", timeStyle: "short" }) : "-");

export function SummonHistory({ snap, me, refresh }: { snap: Snapshot; me: PublicKey; refresh: unknown }) {
  const [rows, setRows] = useState<Row[]>([]);
  const [page, setPage] = useState(0);
  const [state, setState] = useState<"loading" | "ok" | "err">("loading");
  const src = useRef<{ list: Src[]; at: number }>({ list: [], at: 0 });
  const snapRef = useRef(snap); snapRef.current = snap;

  // Reads signatures newest first and decodes only as many transactions as the visible page needs, plus one row to know whether a next page exists.
  const fill = async (need: number, acc0: Row[]) => {
    const out = [...acc0];
    const s = src.current;
    while (out.length < need && s.at < s.list.length) {
      const batch = s.list.slice(s.at, s.at + PAGE);
      s.at += batch.length;
      out.push(...(await Promise.all(batch.map((x) => decode(x, snapRef.current)))).filter((r): r is Row => !!r));
    }
    setRows(out);
  };

  useEffect(() => {
    let live = true;
    setState("loading");
    sources(snapRef.current, me).then(async (list) => {
      if (!live) return;
      src.current = { list, at: 0 };
      await fill(PAGE + 1, []);
      if (live) { setPage(0); setState("ok"); }
    }).catch(() => live && setState("err"));
    return () => { live = false; };
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [me.toBase58(), refresh, snap.banners.length]);

  const go = async (p: number) => { setPage(p); await fill((p + 1) * PAGE + 1, rows); };
  const shown = rows.slice(page * PAGE, page * PAGE + PAGE);
  const hasNext = rows.length > (page + 1) * PAGE || src.current.at < src.current.list.length;

  return (
    <section className="gx-panel sm-hist" data-history>
      <div className="gx-head"><h2>Summon history</h2><span className="rule" /><span className="meta">Read from chain: your reveals on this program, newest first (latest {SIGS} transactions per banner)</span></div>
      {state === "loading" && <div className="gx-empty">Reading your summons from chain…</div>}
      {state === "err" && <div className="gx-empty">Could not read summon history from the RPC.</div>}
      {state === "ok" && !shown.length && <div className="gx-empty">No summons yet.</div>}
      {shown.length > 0 && (
        <table className="sm-hist-table">
          <thead><tr><th>Time</th><th>Banner</th><th>Paid</th><th>Heroes</th><th>Pity after</th><th>Tx</th></tr></thead>
          <tbody>
            {shown.map((r) => (
              <tr key={r.sig} data-hist-row>
                <td className="num">{when(r.time)}</td>
                <td>{r.bannerId === 1 ? "Main" : "Premium"}</td>
                <td className="num">{r.pay}</td>
                <td className="sm-hist-heroes">{r.heroes.map((id, i) => { const st = snap.heroes.get(id)?.stars ?? 3; return <span key={i} className={`hs hs${st}`}>{heroMeta(id).name}<i>{st}★</i></span>; })}</td>
                <td className="num">5★ {r.five}/{r.hard5} · 4★ {r.four}</td>
                <td><a href={`#Verify/${r.sig}`} data-verify-tx>Verify</a> <a href={explorer(r.sig)} target="_blank" rel="noreferrer" title="Raw view on Solana Explorer">↗</a></td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {(page > 0 || hasNext) && (
        <div className="row sm-hist-pager">
          <button className="gx-btn ghost sm" disabled={page === 0} onClick={() => go(page - 1)}>Newer</button>
          <span className="num">Page {page + 1}</span>
          <button className="gx-btn ghost sm" disabled={!hasNext} onClick={() => go(page + 1)}>Older</button>
        </div>
      )}
    </section>
  );
}

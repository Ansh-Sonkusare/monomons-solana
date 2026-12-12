import { CHART, ELEMENTS, TIERS, type Element } from "../v4";

const R = 24;
const cap = (s: string) => s[0].toUpperCase() + s.slice(1);
/** Wheel positions: the four-cycle on a diamond, the Light and Shadow pair to its right. */
const POS: Record<Element, [number, number]> = { water: [190, 50], fire: [290, 140], wind: [190, 230], earth: [90, 140], light: [410, 90], shadow: [510, 200] };
/** Label offset and anchor per element, so no label sits on an arrow. */
const LABEL: Record<Element, [number, number, "start" | "middle" | "end"]> = { water: [0, -R - 8, "middle"], fire: [R + 8, 5, "start"], wind: [0, R + 18, "middle"], earth: [-R - 8, 5, "end"], light: [0, -R - 8, "middle"], shadow: [0, R + 18, "middle"] };

/** Super-effective edges, read from the program's chart: attacker row to defender column. */
const edges = ELEMENTS.flatMap((a, i) => ELEMENTS.flatMap((d, j) => (CHART[i][j] === 15000 ? [[a, d] as const] : [])));

function Arrow({ from, to, both }: { from: Element; to: Element; both: boolean }) {
  const [x1, y1] = POS[from], [x2, y2] = POS[to];
  const len = Math.hypot(x2 - x1, y2 - y1), ux = (x2 - x1) / len, uy = (y2 - y1) / len;
  // Opposite arrows would overlap, so a mutual pair is drawn offset to either side.
  const off = both ? 7 : 0, nx = -uy * off, ny = ux * off;
  const a = [x1 + ux * (R + 4) + nx, y1 + uy * (R + 4) + ny], b = [x2 - ux * (R + 8) + nx, y2 - uy * (R + 8) + ny];
  return <line x1={a[0]} y1={a[1]} x2={b[0]} y2={b[1]} stroke="#f1d79a" strokeWidth="2.5" markerEnd="url(#ob-head)" />;
}

export function ElementWheel() {
  const mutual = (a: Element, d: Element) => edges.some(([x, y]) => x === d && y === a);
  return (
    <figure className="ob-fig">
      <svg viewBox="0 0 600 285" role="img" aria-label="Element wheel. Water beats Fire, Fire beats Wind, Wind beats Earth, Earth beats Water, all at times 1.5. Light and Shadow beat each other at times 1.5.">
        <defs><marker id="ob-head" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0 0 L10 5 L0 10 z" fill="#f1d79a" /></marker></defs>
        {edges.map(([a, d]) => <Arrow key={a + d} from={a} to={d} both={mutual(a, d)} />)}
        {ELEMENTS.map((e) => (
          <g key={e} transform={`translate(${POS[e][0]} ${POS[e][1]})`}>
            <circle r={R} fill="#120e0c" stroke="#c9a24a" strokeWidth="2" />
            <image href={`/elements/${e}.png`} x={-16} y={-16} width={32} height={32} style={{ imageRendering: "pixelated" }} />
            <text x={LABEL[e][0]} y={LABEL[e][1]} textAnchor={LABEL[e][2]} fill="#ece3d0" fontSize="13" fontFamily="Cinzel, serif" letterSpacing="1">{cap(e)}</text>
          </g>
        ))}
        <text x="400" y="190" textAnchor="middle" fill="#f1d79a" fontSize="14" fontFamily="Cinzel, serif">x1.5 both ways</text>
      </svg>
      <figcaption className="dim">An arrow points at the element it beats (x1.5). Against the arrow is resisted (x0.75).</figcaption>
      <table className="ob-matrix">
        <caption>Damage multiplier, attacker (row) against defender (column)</caption>
        <thead><tr><th scope="col"><span className="ob-sr">Attacker</span></th>{ELEMENTS.map((e) => <th key={e} scope="col">{cap(e)}</th>)}</tr></thead>
        <tbody>{ELEMENTS.map((a, i) => (
          <tr key={a}><th scope="row">{cap(a)}</th>{ELEMENTS.map((d, j) => {
            const m = CHART[i][j] / 10000;
            return <td key={d} className={m > 1 ? "up" : m < 1 ? "down" : ""}>{m === 1 ? "1" : `x${m}`}</td>;
          })}</tr>
        ))}</tbody>
      </table>
    </figure>
  );
}

const FLOW = [
  ["1", "Lock in", "You send a hash of your move and a secret salt. Nobody can read it."],
  ["2", "Reveal", "Once both sides are locked, the app reveals your move for you."],
  ["3", "Resolve", "The second reveal resolves the turn in the same transaction."],
] as const;

export function CommitFlow() {
  return (
    <ol className="ob-flow" aria-label="How a turn works">
      {FLOW.map(([n, t, d]) => <li key={n}><span className="ob-flow-n">{n}</span><b>{t}</b><span>{d}</span></li>)}
    </ol>
  );
}

const FROM = [1000, 1100, 1300, 1500, 1700, 1900];
export function TierStrip() {
  return (
    <ul className="ob-tiers" aria-label="Ranked tiers">
      {TIERS.map((t, i) => (
        <li key={t}><img src={`/ranks/${t.toLowerCase()}.png`} width={44} height={44} alt="" /><b>{t}</b><span className="num">{i === 0 ? "start 1,000" : `${FROM[i].toLocaleString("en-US")}+`}</span></li>
      ))}
    </ul>
  );
}

// Off-chain presentation for the DESIGN-v4 section 4 roster: names, flavour and art. Stats and kits come from the chain.
import { variant, type Ability, type Effect, type Kit, type Stars } from "./v4";

type Meta = { name: string; role: string; element: string; art: string };
const H = (name: string, role: string, element: string, art: string): Meta => ({ name, role, element, art });

export const HEROES: Record<number, Meta> = {
  101: H("Seravine Ashcourt", "Pyromancer", "Fire", "heroes/seravine"),
  102: H("Korrath the Unbroken", "Warden", "Stone", "heroes/korrath"),
  103: H("Ilyth Vey", "Duelist", "Wind", "heroes/ilyth"),
  104: H("Maelis of the Low Tide", "Oracle", "Water", "heroes/maelis"),
  201: H("Brannoc Grimtally", "Berserker", "Blood", "heroes/brannoc"),
  202: H("Quill Saradane", "Hexblade", "Shadow", "heroes/quill"),
  203: H("Tamsin Rook", "Ranger", "Frost", "heroes/tamsin"),
  204: H("Oskar Venn", "Alchemist", "Poison", "heroes/oskar"),
  205: H("Ysolde Marr", "Battle-priest", "Light", "heroes/ysolde"),
  206: H("Kael Duskmere", "Spellthief", "Void", "heroes/kael"),
  301: H("Emberpup", "Fire hound", "Fire", "creatures/emberpup"),
  302: H("Mossback", "Moss turtle", "Earth", "creatures/mossback"),
  303: H("Glimmermoth", "Lantern moth", "Light", "creatures/glimmermoth"),
  304: H("Bristlefang", "Tusked boar", "Earth", "creatures/bristlefang"),
  305: H("Puddlewisp", "Water sprite", "Water", "creatures/puddlewisp"),
  306: H("Galeling", "Gust fox kit", "Wind", "creatures/galeling"),
  // PvE enemies (HeroDefs 9xx, on no banner), each with its own art.
  901: H("Slime", "Bog slime", "Water", "monsters/enemy-slime"),
  902: H("Fox Spirit", "Shade fox", "Shadow", "monsters/enemy-foxspirit"),
  903: H("Stone Golem", "Rock guardian", "Earth", "monsters/enemy-golem"),
  904: H("Wyrm", "Cinder drake", "Fire", "monsters/enemy-wyrm"),
  905: H("Mossling", "Bog sprout", "Earth", "monsters/mossling"),
  906: H("Voltwing", "Storm hawk", "Wind", "monsters/voltwing"),
  907: H("Aurelion", "Sun warden", "Light", "monsters/aurelion"),
};
export const cap = (s: string) => s[0].toUpperCase() + s.slice(1);
export const heroMeta = (id: number): Meta => HEROES[id] ?? H(`Hero #${id}`, "Unknown", "", "creatures/emberpup");
export const artUrl = (id: number) => `/${heroMeta(id).art}.png`;
/** Card rarity palette (cards.css .r1 blue, .r2 violet, .r3 gold). */
export const rarityClass = (stars: Stars) => `r${stars - 2}`;

const turns = (n: number) => `${n} turn${n === 1 ? "" : "s"}`;
const sign = (n: number) => (n > 0 ? `+${n}` : `${n}`);

/** One effect as a short phrase: "Damage 80%", "DoT 40% x3", "Foe ATK -30% 2t". */
export function describeEffect(e: Effect): string {
  const k = variant(e);
  const a = e[k];
  switch (k) {
    case "none": return "";
    case "damage": return `Damage ${a.pctAtk}%${a.pierceBps ? `, pierce ${a.pierceBps / 100}%` : ""}${a.lifestealBps ? `, lifesteal ${a.lifestealBps / 100}%` : ""}`;
    case "dot": return `Burn ${a.pctAtk}% (${turns(a.turns)})`;
    case "heal": return `Heal ${a.pctMaxHp}% HP`;
    case "shield": return `Shield ${a.pctMaxHp}% HP`;
    case "stun": return `Stun ${turns(a.turns)}`;
    case "modify": return `${variant(a.target) === "me" ? "Self" : "Foe"} ${variant(a.stat).toUpperCase()} ${sign(a.bps / 100)}% (${turns(a.turns)})`;
    case "energy": return `${variant(a.target) === "me" ? "Self" : "Foe"} energy ${sign(a.amount)}`;
    case "cleanse": return "Cleanse";
    case "extraTurn": return "Extra turn";
    case "dispelShield": return "Dispel shield";
    default: return k;
  }
}

// Non-breaking spaces keep each effect on one line; lines break only between effects.
export const abilityText = (a: Ability): string => a.effects.map(describeEffect).filter(Boolean).map((t) => t.replace(/ /g, "\u00a0")).join(" · ");

export type Slot = { key: "basic" | "skill" | "burst"; name: string; meta: string; text: string };
/** The three ability rows of a kit, with their cooldown or energy cost. */
export function kitRows(kit: Kit): Slot[] {
  return [
    { key: "basic", name: "Basic", meta: "free", text: abilityText(kit.basic) },
    { key: "skill", name: "Skill", meta: `cd ${kit.skill.cooldown}`, text: abilityText(kit.skill) },
    { key: "burst", name: "Burst", meta: `${kit.burst.cost} energy`, text: abilityText(kit.burst) },
  ];
}

const STAT = { atk: "ATK", def: "DEF", hp: "HP", spd: "SPD" } as const;
/** One constellation level as a phrase: "+3% ATK", "Skill cooldown -1", "Burst cost -10", "+3% effect power". */
export function describeBonus(b: Record<string, Record<string, any>>): string {
  const k = Object.keys(b)[0], a = b[k];
  switch (k) {
    case "stat": return `+${a.bps / 100}% ${STAT[Object.keys(a.stat)[0] as keyof typeof STAT]}`;
    case "cooldown": return "Skill cooldown -1";
    case "energyCost": return `Burst cost -${a.amount}`;
    case "effectPct": return `+${a.bps / 100}% effect power`;
    default: return k;
  }
}

// Cosmetics: the program stores only ids, prices and ownership. Names, art and the equipped choice live here.
import { useSyncExternalStore } from "react";
import { useApp } from "./App";

export type Slot = "frame" | "title";
/** `title` is the text shown beside a name, for a title item. */
export type CosmeticDef = { id: number; slot: Slot; name: string; text: string; title?: string };

/** Ids the seed script creates. A cosmetic on chain with no entry here is hidden. */
export const COSMETICS: CosmeticDef[] = [
  { id: 1, slot: "frame", name: "Gilded Frame", text: "Leaded gold with a jewelled pane at each corner, the way the Glaziers mount an echo worth keeping." },
  { id: 2, slot: "title", name: "Bellwright's Title", title: "Bellwright", text: "Worn by those who tend the frame of the Unhanded Bell, though no hand has ever rung it." },
  { id: 3, slot: "frame", name: "Ashen Halo", text: "Ash from a window that went dark, still warm. An ember glow rings the card; only shards buy it." },
];
export const defOf = (id: number) => COSMETICS.find((c) => c.id === id);

type Equip = Partial<Record<Slot, number>>;
const key = (wallet: string) => `monomons-equip:${wallet}`;
const EVENT = "monomons-equip";
const subscribe = (cb: () => void) => { addEventListener(EVENT, cb); addEventListener("storage", cb); return () => { removeEventListener(EVENT, cb); removeEventListener("storage", cb); }; };

/** Equip (or, with `id` null, unequip) one slot for this wallet. Kept in this browser only. */
export function setEquip(wallet: string, slot: Slot, id: number | null) {
  const next: Equip = JSON.parse(localStorage.getItem(key(wallet)) ?? "{}");
  if (id === null) delete next[slot]; else next[slot] = id;
  localStorage.setItem(key(wallet), JSON.stringify(next));
  dispatchEvent(new Event(EVENT));
}

/** The connected wallet's equipped frame and title, only those it still owns. */
export function useEquipped(): { frame?: CosmeticDef; title?: CosmeticDef } {
  const { w, snap } = useApp();
  const raw = useSyncExternalStore(subscribe, () => (w ? localStorage.getItem(key(w.publicKey.toBase58())) : null) ?? "{}");
  const eq: Equip = JSON.parse(raw);
  const pick = (slot: Slot) => { const id = eq[slot]; const d = id === undefined ? undefined : defOf(id); return d && d.slot === slot && snap?.owned.has(d.id) ? d : undefined; };
  return { frame: pick("frame"), title: pick("title") };
}

/** A title shown beside a name. */
export const TitleTag = ({ def }: { def?: CosmeticDef }) => (def?.title ? <span className="cs-title" data-title={def.id}>{def.title}</span> : null);

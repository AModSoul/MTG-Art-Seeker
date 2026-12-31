import type { BoardRow } from "@/bindings/BoardRow";
import type { PickedArt } from "@/bindings/PickedArt";
import type { WishKind } from "@/bindings/WishKind";
import type { Option } from "@/utils/options";

/** A row with its place on the board, which is how it's named to the Rust side. */
export interface PlacedRow {
  row: BoardRow;
  at: number;
}

export type RowSort = "deck" | "name" | "card" | "wanting" | "picked";

export const ROW_SORTS: Option<RowSort>[] = [
  { value: "deck", label: "Deck order" },
  { value: "name", label: "Theme name" },
  { value: "card", label: "Card name" },
  { value: "wanting", label: "Still to find first" },
  { value: "picked", label: "Picked first" },
];

/** The Magic card a row is for. */
export function cardName(row: BoardRow): string {
  return row.face?.name ?? row.name;
}

/** What a row is called in its deck. */
export function rowName(row: BoardRow): string {
  return row.nickname || cardName(row);
}

/** The art picked for a row, unless it keeps Magic's own after all. */
export function artOf(row: BoardRow): PickedArt | null {
  return row.idea === "keepOriginal" ? null : row.pick;
}

/** Whether a row still needs art. */
export function isWanting(row: BoardRow): boolean {
  return row.pick === null && row.idea !== "keepOriginal";
}

const compareNames = new Intl.Collator("en", { numeric: true, sensitivity: "base" }).compare;

/** A name as it's looked up in a list: The Master Sword is under M. */
function listed(name: string): string {
  return name.replace(/^the\s+/i, "");
}

/** Whether it has its art yet, for those that don't to come first. */
function progress(row: BoardRow): number {
  if (isWanting(row)) return 0;
  return artOf(row) ? 1 : 2;
}

/** The order the deck's own list has them in. The other faces of a card that was corrected are at
 * the end of the board, and are shown beside its first. */
function byDeck(a: PlacedRow, b: PlacedRow): number {
  return a.row.card - b.row.card || a.at - b.at;
}

const COMPARE: Record<RowSort, (a: BoardRow, b: BoardRow) => number> = {
  deck: () => 0,
  name: (a, b) => compareNames(listed(rowName(a)), listed(rowName(b))),
  card: (a, b) => compareNames(listed(cardName(a)), listed(cardName(b))),
  wanting: (a, b) => progress(a) - progress(b),
  // Then those that keep Magic's own, which are done too.
  picked: (a, b) => ((progress(a) + 2) % 3) - ((progress(b) + 2) % 3),
};

export function sortRows(rows: readonly PlacedRow[], sort: RowSort): PlacedRow[] {
  return rows.toSorted((a, b) => COMPARE[sort](a.row, b.row) || byDeck(a, b));
}

const GROUPS: { kind: WishKind | null; label: string }[] = [
  { kind: "item", label: "Items" },
  { kind: "character", label: "Characters" },
  { kind: "location", label: "Places" },
  { kind: "creature", label: "Creatures" },
  { kind: "event", label: "Events" },
  { kind: null, label: "No category" },
];

export interface RowGroup {
  label: string;
  rows: PlacedRow[];
}

/** What kind of thing a row's art should show: what its first wish that says so is. */
function kindOf(row: BoardRow): WishKind | null {
  return row.wishes.find(({ kind }) => kind !== null)?.kind ?? null;
}

/** Splits rows by what kind of thing they show, each in the order they came in. */
export function groupRows(rows: readonly PlacedRow[]): RowGroup[] {
  return GROUPS.map(({ kind, label }) => ({
    label,
    rows: rows.filter(({ row }) => kindOf(row) === kind),
  })).filter((group) => group.rows.length > 0);
}

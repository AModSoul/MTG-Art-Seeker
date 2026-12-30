import type { Board } from "@/bindings/Board";
import type { BoardRow } from "@/bindings/BoardRow";
import type { BoardSummary } from "@/bindings/BoardSummary";

/** A row with nothing found for it yet, for the others to start from. */
const row: BoardRow = {
  card: 0,
  name: "Sol Ring",
  quantity: 1,
  face: { name: "Sol Ring", set: "TRC", number: "499", index: 0, splitHalf: false },
  nickname: "The Triforce",
  from: "Ocarina of Time",
  idea: "decided",
  wishes: [{ name: "Triforce", kind: "item", aliases: ["Golden Power"] }],
  notes: "Gold, on black",
  link: "",
  artist: "",
  pick: null,
};

export const wantedRow = row;

/** One with art large enough, credited. */
export const pickedRow: BoardRow = {
  ...row,
  card: 1,
  name: "Command Tower",
  face: { name: "Command Tower", set: "CMM", number: "350", index: 0, splitHalf: false },
  nickname: "Hyrule Castle",
  wishes: [{ name: "Hyrule Castle", kind: "location", aliases: [] }],
  notes: "",
  pick: {
    path: "/home/user/Pictures/MTG Art/Hyrule/themed/Command Tower (Jane Doe) [CMM] {350}.png",
    artist: "Jane Doe",
    url: "https://cdn.example.com/castle.png",
    page: "https://example.com/art/castle",
    size: { width: 3840, height: 2160 },
    print: { dpi: 1409, quality: "good" },
    version: 1,
  },
};

/** A small picture nobody is credited for yet. */
export const smallRow: BoardRow = {
  ...pickedRow,
  card: 2,
  name: "Forest",
  quantity: 6,
  face: { name: "Forest", set: "MDD", number: "301", index: 0, splitHalf: false },
  nickname: "Kokiri Forest / Lost Woods",
  idea: "undecided",
  wishes: [
    { name: "Kokiri Forest", kind: null, aliases: [] },
    { name: "Lost Woods", kind: null, aliases: [] },
  ],
  pick: {
    path: "/home/user/Pictures/MTG Art/Hyrule/themed/Forest (Unknown Artist) [MDD] {301}.jpg",
    artist: "",
    url: null,
    page: null,
    size: { width: 600, height: 400 },
    print: { dpi: 261, quality: "small" },
    version: 1,
  },
};

export const originalRow: BoardRow = {
  ...row,
  card: 3,
  name: "Swamp",
  nickname: "",
  from: "",
  idea: "keepOriginal",
  wishes: [],
  notes: "",
  face: { name: "Swamp", set: "MDD", number: "298", index: 0, splitHalf: false },
};

/** A name neither the card data nor Scryfall knows. */
export const unknownRow: BoardRow = {
  ...row,
  card: 4,
  name: "Sol Rign",
  nickname: "Tingle Tuner",
  face: null,
};

export const hyrule: Board = {
  id: "18a1-2b",
  title: "Hyrule",
  theme: { name: "The Legend of Zelda", search: "zelda" },
  rows: [wantedRow, pickedRow, smallRow, originalRow, unknownRow],
};

export const summaries: BoardSummary[] = [
  { id: hyrule.id, title: "Hyrule", rows: 103, picked: 34 },
  { id: "18a1-3c", title: "Termina", rows: 101, picked: 0 },
];

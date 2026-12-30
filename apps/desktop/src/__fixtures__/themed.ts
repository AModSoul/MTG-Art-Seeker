import type { Board } from "@/bindings/Board";
import type { BoardRow } from "@/bindings/BoardRow";
import type { BoardSummary } from "@/bindings/BoardSummary";
import type { FoundArt } from "@/bindings/FoundArt";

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
  shape: "deck",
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
  theme: { name: "The Legend of Zelda", search: "zelda", leaveOut: "", wikis: "", shape: null },
  rows: [wantedRow, pickedRow, smallRow, originalRow, unknownRow],
};

/** What was found for a row: official art, fan art, and a small preview of newer art. */
export const foundArt: FoundArt[] = [
  {
    id: 1,
    site: "wiki",
    path: "/cache/found/found-1.jpg",
    title: "ALttP Triforce Artwork",
    artist: "",
    size: { width: 1441, height: 1432 },
    print: { dpi: 688, quality: "good" },
    shape: "square",
    official: true,
    largerOnPage: false,
    maybeGenerated: false,
    nsfw: false,
    year: null,
    hasPage: true,
  },
  {
    id: 2,
    site: "danbooru",
    path: "/cache/found/found-2.jpg",
    title: "triforce",
    artist: "jane doe",
    size: { width: 2894, height: 4093 },
    print: { dpi: 1382, quality: "good" },
    shape: "tall",
    official: false,
    largerOnPage: false,
    maybeGenerated: false,
    nsfw: false,
    year: 2019,
    hasPage: true,
  },
  {
    id: 3,
    site: "deviantart",
    path: "/cache/found/found-3.jpg",
    title: "The Golden Power",
    artist: "Mary-Major",
    size: { width: 600, height: 420 },
    print: { dpi: 274, quality: "small" },
    shape: "wide",
    official: false,
    largerOnPage: true,
    maybeGenerated: true,
    nsfw: false,
    year: 2026,
    hasPage: true,
  },
];

export const summaries: BoardSummary[] = [
  { id: hyrule.id, title: "Hyrule", rows: 103, picked: 34 },
  { id: "18a1-3c", title: "Termina", rows: 101, picked: 0 },
];

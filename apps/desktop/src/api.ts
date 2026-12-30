// Typed wrappers over the app's Tauri commands (src-tauri/src/lib.rs). The types
// come from the Rust core through ts-rs — regenerate them with `npm run bindings`.

import { Channel, invoke } from "@tauri-apps/api/core";

import type { ArtSource } from "@/bindings/ArtSource";
import type { Board } from "@/bindings/Board";
import type { BoardEdit } from "@/bindings/BoardEdit";
import type { BoardRow } from "@/bindings/BoardRow";
import type { BoardSummary } from "@/bindings/BoardSummary";
import type { CardAnvilSend } from "@/bindings/CardAnvilSend";
import type { CardAnvilStatus } from "@/bindings/CardAnvilStatus";
import type { CardDataStatus } from "@/bindings/CardDataStatus";
import type { DeckSearch } from "@/bindings/DeckSearch";
import type { KnownSource } from "@/bindings/KnownSource";
import type { FoundEvent } from "@/bindings/FoundEvent";
import type { ListFile } from "@/bindings/ListFile";
import type { ParsedList } from "@/bindings/ParsedList";
import type { PresetInfo } from "@/bindings/PresetInfo";
import type { FullArt } from "@/bindings/FullArt";
import type { RunEvent } from "@/bindings/RunEvent";
import type { RowArt } from "@/bindings/RowArt";
import type { RowEdit } from "@/bindings/RowEdit";
import type { RunInput } from "@/bindings/RunInput";
import type { SavedFile } from "@/bindings/SavedFile";
import type { SearchEvent } from "@/bindings/SearchEvent";
import type { Site } from "@/bindings/Site";
import type { Settings } from "@/bindings/Settings";
import type { Theme } from "@/bindings/Theme";
import type { ThemedEvent } from "@/bindings/ThemedEvent";
import type { ThemedSite } from "@/bindings/ThemedSite";

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  parseCardList: (text: string) => invoke<ParsedList>("parse_card_list", { text }),
  listPresets: () => invoke<PresetInfo[]>("list_presets"),
  countSearch: (query: string, settings: Settings) =>
    invoke<number>("count_search", { query, settings }),
  /** The precon decks `query` matches, newest first, up to `limit` of them. */
  searchDecks: (query: string, limit: number) =>
    invoke<DeckSearch>("search_decks", { query, limit }),
  /** Where the picture of a deck's box is saved; `null` when there's none. */
  deckBox: (fileName: string) => invoke<string | null>("deck_box", { fileName }),
  readCardList: (path: string) => invoke<ListFile>("read_card_list", { path }),
  cancelRun: (id: number) => invoke<void>("cancel_run", { id }),
  /** Answers run `run`'s question whether to add the tokens its cards make. */
  importTokens: (run: number, importThem: boolean) =>
    invoke<void>("import_tokens", { run, import: importThem }),
  revealFile: (path: string) => invoke<void>("reveal_file", { path }),
  openFolder: (path: string) => invoke<void>("open_folder", { path }),
  cardDataStatus: () => invoke<CardDataStatus>("card_data_status"),
  openDiscord: () => invoke<void>("open_discord"),

  /** Sends the art run `run` saved to Card Anvil: job `jobs`' art, or with `null`, all of
   * it. Resolves once Card Anvil has taken it, or once it's clear it won't. */
  sendToCardAnvil: (run: number, jobs: number[] | null, settings: Settings) =>
    invoke<CardAnvilSend>("send_to_card_anvil", { run, jobs, settings }),
  /** Whether Card Anvil takes `request`, a send that came back `notYetTaken`, after all.
   * Resolves once it has, or after a few minutes with `false`. */
  cardAnvilTaken: (request: string) => invoke<boolean>("card_anvil_taken", { request }),
  /** The Card Anvil art is sent to: `path`, the one the user chose, while it's there,
   * otherwise the installed one. */
  cardAnvilStatus: (path: string | null) => invoke<CardAnvilStatus>("card_anvil_status", { path }),
  openCardAnvilSite: () => invoke<void>("open_card_anvil_site"),

  confirmFoundArt: (token: number, save: boolean) =>
    invoke<void>("confirm_found_art", { token, save }),
  /** Saves image `index` of the page images named by `token`, or with `null`, none. */
  choosePageImage: (token: number, index: number | null) =>
    invoke<void>("choose_page_image", { token, index }),
  /** Where a saved face's art is known to be: MTGPics, Scryfall, the copies the user found. */
  artSources: (run: number, job: number, face: number) =>
    invoke<KnownSource[]>("art_sources", { run, job, face }),
  /** Saves a face's art again from `source` (for a found copy, the one `copy` names), in
   * place of the file saved for it. */
  saveArtFrom: (run: number, job: number, face: number, source: ArtSource, copy: number | null) =>
    invoke<SavedFile>("save_art_from", { run, job, face, source, copy }),
  openFoundPage: (run: number, job: number, face: number) =>
    invoke<void>("open_found_page", { run, job, face }),

  /** Opens `site`, in a window of its own, to look for a larger copy of a
   * saved face's art. What becomes of each image the user saves there arrives
   * on `onEvent`. */
  findLargerCopy: (
    run: number,
    job: number,
    face: number,
    site: Site,
    onEvent: (event: FoundEvent) => void,
  ) => {
    const channel = new Channel<FoundEvent>(onEvent);
    return invoke<void>("find_larger_copy", { run, job, face, site, onEvent: channel });
  },

  /** Starts a run; its events arrive on `onEvent`, ending with `finished`. */
  startRun: (input: RunInput, settings: Settings, onEvent: (event: RunEvent) => void) => {
    const channel = new Channel<RunEvent>();
    // Tauri's Channel has no addEventListener; onmessage is its only API.
    // oxlint-disable-next-line unicorn/prefer-add-event-listener
    channel.onmessage = onEvent;
    return invoke<number>("start_run", { input, settings, onEvent: channel });
  },

  /** The themed decks the user has, the last changed first. */
  listBoards: () => invoke<BoardSummary[]>("list_boards"),
  /** Starts a themed deck from a wish list: a spreadsheet's cells, JSON or a card list. A
   * `title` or `theme` left blank is the list's own, and without one of those either, the
   * title is `fileName`. */
  createBoard: (text: string, title: string, fileName: string, theme: Theme, settings: Settings) =>
    invoke<Board>("create_board", { text, title, fileName, theme, settings }),
  openBoard: (id: string) => invoke<Board>("open_board", { id }),
  /** Forgets a themed deck; its art stays. */
  deleteBoard: (id: string) => invoke<void>("delete_board", { id }),
  /** Changes a deck's title, or its theme and how it's searched for. */
  editBoard: (id: string, edit: BoardEdit) => invoke<Board>("edit_board", { id, edit }),
  /** Gives a row whose name no card has the card called `name`. The deck gets another row for
   * each other face it has. */
  correctBoardCard: (board: string, row: number, name: string, settings: Settings) =>
    invoke<Board>("correct_board_card", { board, row, name, settings }),
  editBoardRow: (board: string, row: number, edit: RowEdit) =>
    invoke<BoardRow>("edit_board_row", { board, row, edit }),
  /** Credits a row's art to `artist`, and renames its file to match. */
  creditBoardRow: (board: string, row: number, artist: string, settings: Settings) =>
    invoke<BoardRow>("credit_board_row", { board, row, artist, settings }),
  openBoardPage: (board: string, row: number) => invoke<void>("open_board_page", { board, row }),
  /** Who made each picture picked for a deck, and where it's from. */
  boardCredits: (id: string) => invoke<string>("board_credits", { id }),
  sendBoardToCardAnvil: (id: string, settings: Settings) =>
    invoke<CardAnvilSend>("send_board_to_card_anvil", { id, settings }),

  /** Looks for the art of every row that needs some, on the sites that let an app ask, and
   * answers with those rows. What's found arrives on `onEvent`, ending with `finished`. */
  searchBoardArt: (board: string, settings: Settings, onEvent: (event: SearchEvent) => void) => {
    const channel = new Channel<SearchEvent>(onEvent);
    return invoke<number[]>("search_board_art", { board, settings, onEvent: channel });
  },
  stopBoardSearch: () => invoke<void>("stop_board_search"),
  /** Looks for `wish` to be the art of a row, on the same sites. With `more`, for what it hasn't
   * found yet, which comes after what it has. */
  searchRowArt: (board: string, row: number, wish: string, more: boolean, settings: Settings) =>
    invoke<RowArt | null>("search_row_art", { board, row, wish, more, settings }),
  /** Forgets what was found with NSFW allowed, and stops what's still looking for it. */
  turnSafeSearchOn: () => invoke<void>("turn_safe_search_on"),
  /** Downloads the picture `id` that was found for a row, to see it large. */
  viewFoundArt: (board: string, row: number, id: number) =>
    invoke<FullArt>("view_found_art", { board, row, id }),
  /** Makes the picture `id` that was found for a row the row's art. */
  pickFoundArt: (board: string, row: number, id: number, settings: Settings) =>
    invoke<BoardRow>("pick_found_art", { board, row, id, settings }),
  /** Opens the page of the picture `id` that was found for a row, in a window of its own, to
   * save a larger copy from. */
  openFoundArt: (
    board: string,
    row: number,
    id: number,
    settings: Settings,
    onEvent: (event: ThemedEvent) => void,
  ) => {
    const channel = new Channel<ThemedEvent>(onEvent);
    return invoke<void>("open_found_art", { board, row, id, settings, onEvent: channel });
  },
  /** Opens the page to get a key for Brave's search. */
  openBraveKeys: () => invoke<void>("open_brave_keys"),

  /** Opens `site`, in a window of its own, searching for `wish` to be the art of a row. What
   * becomes of each image the user saves there arrives on `onEvent`. */
  findThemedArt: (
    board: string,
    row: number,
    wish: string,
    site: ThemedSite,
    settings: Settings,
    onEvent: (event: ThemedEvent) => void,
  ) => {
    const channel = new Channel<ThemedEvent>(onEvent);
    return invoke<void>("find_themed_art", { board, row, wish, site, settings, onEvent: channel });
  },
};

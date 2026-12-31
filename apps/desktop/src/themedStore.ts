import { create } from "zustand";
import { persist } from "zustand/middleware";

import { api } from "@/api";
import type { ArtShape } from "@/bindings/ArtShape";
import type { Board } from "@/bindings/Board";
import type { BoardEdit } from "@/bindings/BoardEdit";
import type { BoardRow } from "@/bindings/BoardRow";
import type { BoardSummary } from "@/bindings/BoardSummary";
import type { FoundArt } from "@/bindings/FoundArt";
import type { FullArt } from "@/bindings/FullArt";
import type { RowEdit } from "@/bindings/RowEdit";
import type { SiteTrouble } from "@/bindings/SiteTrouble";
import type { Theme } from "@/bindings/Theme";
import type { ThemedEvent } from "@/bindings/ThemedEvent";
import type { ThemedSite } from "@/bindings/ThemedSite";
import type { Wish } from "@/bindings/Wish";
import type { WishKind } from "@/bindings/WishKind";
import { showError, showInfo, showLoading, showSuccess, showWarning } from "@/notify";
import { FOUND_TOAST, send, useRun, useSettings } from "@/store";
import { shapeFor } from "@/utils/foundArt";
import type { RowSort } from "@/utils/themedRows";
import { toaster } from "@mtg-art/ui/toaster";

// --- Themed decks: boards the Rust side keeps, a file each --------------------

interface ThemedState {
  /** Whether themed decks are shown in place of the downloader. */
  shown: boolean;
  /** The user's themed decks; `null` until they're read. */
  boards: BoardSummary[] | null;
  /** The one that's open. */
  board: Board | null;
  /** The pictures found for each deck's rows since the app started, by the deck's id and the
   * row's place in it. */
  found: Record<string, Record<number, FoundArt[]>>;
  /** The only shape each of those was looked for in, as `found` is; `null` for any. */
  foundShapes: Record<string, Record<number, ArtShape | null>>;
  /** Which of those was picked for each row, as `found` is. */
  chosen: Record<string, Record<number, ChosenArt>>;
  /** Where the pictures begin that were last added to a row's, until they've been shown. */
  added: AddedArt | null;
  /** The search for a whole deck's art, while it goes on. */
  search: DeckSearching | null;
  /** The found pictures that have been looked at large, by their ids: `null` for one that
   * couldn't be downloaded. */
  full: Record<number, FullArt | null>;
}

interface ChosenArt {
  id: number;
  /** The version of the row's pick that it was saved as. With another, it's been replaced. */
  version: number;
}

interface AddedArt {
  board: string;
  row: number;
  /** The place of the first among the row's pictures. */
  from: number;
}

interface DeckSearching {
  board: string;
  /** How many rows it's looking for, and how many it has looked for. `total` is `null` until
   * it says. */
  total: number | null;
  done: number;
}

export const useThemed = create<ThemedState>()(() => ({
  shown: false,
  boards: null,
  board: null,
  found: {},
  foundShapes: {},
  chosen: {},
  added: null,
  search: null,
  full: {},
}));

/** The width the art list starts at, in pixels: two pictures side by side. */
export const ART_LIST_WIDTH = 380;

interface ThemedLayoutState {
  /** Whether the cards are in one list, or grouped by what they show. */
  mode: "list" | "groups";
  sort: RowSort;
  /** The art list's width beside the preview, in pixels. */
  artWidth: number;
}

/** How the user likes a themed deck laid out, kept between launches. */
export const useThemedLayout = create<ThemedLayoutState>()(
  persist((): ThemedLayoutState => ({ mode: "list", sort: "deck", artWidth: ART_LIST_WIDTH }), {
    name: "themed-layout",
  }),
);

export function showThemed(shown: boolean) {
  useThemed.setState({ shown });
}

export async function loadBoards() {
  try {
    useThemed.setState({ boards: await api.listBoards() });
  } catch (error) {
    showError("Couldn't list your themed decks", error);
  }
}

/** Starts a themed deck from the wish list `text`, and opens it. Whether it did. `fileName`,
 * of the file `text` is from, is its title if neither the user nor the list gave one. */
export async function createBoard(
  text: string,
  title: string,
  fileName: string,
  theme: Theme,
): Promise<boolean> {
  const { settings } = useSettings.getState();
  if (!settings) return false;
  try {
    useThemed.setState({ board: await api.createBoard(text, title, fileName, theme, settings) });
    return true;
  } catch (error) {
    showError("Couldn't start the deck", error);
    return false;
  }
}

export async function openBoard(id: string) {
  try {
    useThemed.setState({ board: await api.openBoard(id) });
  } catch (error) {
    showError("Couldn't open the deck", error);
  }
}

/** Goes back to the list of decks, which is read again: the open one has changed. */
export function closeBoard() {
  useThemed.setState({ board: null, boards: null });
}

export async function deleteBoard(id: string) {
  try {
    await api.deleteBoard(id);
  } catch (error) {
    showError("Couldn't remove the deck", error);
  }
  await loadBoards();
}

/** Puts `row` in its place on board `board`, if that's still the open one. */
function replaceRow(board: string, at: number, row: BoardRow) {
  useThemed.setState((state) =>
    state.board?.id === board
      ? { board: { ...state.board, rows: state.board.rows.with(at, row) } }
      : {},
  );
}

/** Changes the open deck itself. Whether it did. */
export async function editBoard(edit: BoardEdit): Promise<boolean> {
  const { board } = useThemed.getState();
  if (!board) return false;
  try {
    replaceBoard(await api.editBoard(board.id, edit));
    return true;
  } catch (error) {
    showError("Couldn't save the change", error);
    return false;
  }
}

/** Puts `board` in place of the open one, if it's still that. */
function replaceBoard(board: Board) {
  useThemed.setState((state) => (state.board?.id === board.id ? { board } : {}));
}

/** Gives row `at`, whose name no card has, the card called `name`. */
export async function correctCard(at: number, name: string) {
  const { board } = useThemed.getState();
  const { settings } = useSettings.getState();
  if (!board || !settings) return;
  try {
    replaceBoard(await api.correctBoardCard(board.id, at, name, settings));
  } catch (error) {
    showError("Couldn't correct the card", error);
  }
}

export async function editRow(at: number, edit: RowEdit) {
  const { board } = useThemed.getState();
  if (!board) return;
  try {
    replaceRow(board.id, at, await api.editBoardRow(board.id, at, edit));
  } catch (error) {
    showError("Couldn't save the change", error);
  }
}

/** Settles once every artist typed so far is saved. */
let crediting: Promise<unknown> = Promise.resolve();

export function creditRow(at: number, artist: string) {
  crediting = Promise.all([crediting, saveCredit(at, artist)]);
}

async function saveCredit(at: number, artist: string) {
  const { board } = useThemed.getState();
  const { settings } = useSettings.getState();
  if (!board || !settings) return;
  try {
    replaceRow(board.id, at, await api.creditBoardRow(board.id, at, artist, settings));
  } catch (error) {
    showError("Couldn't save the artist", error);
  }
}

/** Makes `words` row `at`'s first wish if it hadn't been searched for by them before, so
 * they're there next time. */
async function rememberWish(row: BoardRow, at: number, words: string) {
  if (!wishFor(row, words)) {
    await editRow(at, { wishes: [{ name: words, kind: null, aliases: [] }, ...row.wishes] });
  }
}

/** The wish of `row` that `words` name, by its own name or another: capitals don't matter, as
 * they don't to the search. */
export function wishFor(row: BoardRow, words: string): Wish | undefined {
  const wanted = words.trim().toLowerCase();
  return row.wishes.find(({ name, aliases }) =>
    [name, ...aliases].some((other) => other.toLowerCase() === wanted),
  );
}

/** Says what kind of thing `words` are, for row `at`: `null` for any. They become its first
 * wish, if they weren't one. */
export async function setKind(at: number, words: string, kind: WishKind | null) {
  const row = useThemed.getState().board?.rows[at];
  const name = words.trim();
  if (!row || !name) return;
  const wish = wishFor(row, name);
  await editRow(at, {
    wishes: wish
      ? row.wishes.map((other) => (other === wish ? { ...wish, kind } : other))
      : [{ name, kind, aliases: [] }, ...row.wishes],
  });
}

/** Keeps the pictures found for row `at` of deck `board`, as it was when they were looked for.
 * Whether it did: not if Safe Search was turned on while they were on their way. */
function keepFound({ id, rows, theme }: Board, at: number, art: FoundArt[]): boolean {
  // Where the last ones began says nothing of these.
  const stillAdded = (added: AddedArt | null) =>
    added?.board === id && added.row === at ? null : added;
  if (!useSettings.getState().settings?.allowNsfw && art.some(({ nsfw }) => nsfw)) {
    // They took the place of what was there, on the Rust side.
    useThemed.setState(({ found, added }) => {
      const { [at]: _, ...others } = found[id] ?? {};
      return { found: { ...found, [id]: others }, added: stillAdded(added) };
    });
    return false;
  }
  const row = rows[at];
  const shape = row ? shapeFor(row, theme) : null;
  useThemed.setState(({ found, foundShapes, added }) => ({
    added: stillAdded(added),
    found: { ...found, [id]: { ...found[id], [at]: art } },
    foundShapes: { ...foundShapes, [id]: { ...foundShapes[id], [at]: shape } },
  }));
  return true;
}

/** Turns Safe Search off, or back on: then what was found without it goes, and what's still
 * looking without it stops. What was picked stays. */
export async function allowNsfw(allow: boolean) {
  useSettings.getState().update({ allowNsfw: allow });
  if (allow) return;
  let removed = 0;
  const { found, search } = useThemed.getState();
  const kept: typeof found = {};
  for (const [board, rows] of Object.entries(found)) {
    const left: Record<number, FoundArt[]> = {};
    for (const [at, art] of Object.entries(rows)) {
      const safe = art.filter(({ nsfw }) => !nsfw);
      removed += art.length - safe.length;
      // A row with none left hasn't been looked for, rather than has nothing.
      if (safe.length === art.length) left[Number(at)] = art;
      else if (safe.length > 0) left[Number(at)] = safe;
    }
    kept[board] = left;
  }
  if (removed > 0) useThemed.setState({ found: kept, added: null });
  if (removed > 0 || search) {
    showInfo("Safe Search is on", {
      description:
        removed > 0
          ? "The pictures found without it were removed. Search again for others."
          : "Any search without it has stopped.",
    });
  }
  try {
    await api.turnSafeSearchOn();
  } catch (error) {
    showError("Couldn't stop the searches without Safe Search", error);
  }
}

function showTrouble(trouble: SiteTrouble[]) {
  if (trouble.length === 0) return;
  showWarning("Some sites couldn't be searched", {
    description: trouble.map(({ site, message }) => `${site}: ${message}.`).join(" "),
  });
}

/** Looks for the art of every row of the open deck that needs some. */
export async function searchDeck() {
  const { board } = useThemed.getState();
  const { settings } = useSettings.getState();
  if (!board || !settings) return;
  const search: DeckSearching = { board: board.id, total: null, done: 0 };
  // Another search takes this one's place, and then what's left of this isn't shown.
  let current = search;
  const isCurrent = () => useThemed.getState().search === current;
  const show = (change: Partial<DeckSearching>) => {
    if (!isCurrent()) return;
    current = { ...current, ...change };
    useThemed.setState({ search: current });
  };
  useThemed.setState({ search });
  try {
    const rows = await api.searchBoardArt(board.id, settings, (event) => {
      if (event.event === "found") {
        keepFound(board, event.row, event.art);
        show({ done: current.done + 1 });
      } else if (event.event === "skipped") {
        show({ done: current.done + 1 });
      } else if (isCurrent()) {
        useThemed.setState({ search: null });
        showTrouble(event.trouble);
      }
    });
    show({ total: rows.length });
  } catch (error) {
    if (isCurrent()) useThemed.setState({ search: null });
    showError("Couldn't search for the art", error);
  }
}

export async function stopSearch() {
  try {
    await api.stopBoardSearch();
  } catch (error) {
    showError("Couldn't stop the search", error);
  }
}

/** Looks for `wish` on every site that lets an app ask, to be the art of row `at`. With `more`,
 * what's found is shown after what was. */
export async function searchRow(at: number, wish: string, more = false) {
  const { board } = useThemed.getState();
  const row = board?.rows[at];
  const words = wish.trim();
  if (!board || !row || !words) return;
  await rememberWish(row, at, words);
  // As they are now that it's searched for.
  const { settings } = useSettings.getState();
  if (!settings) return;
  try {
    const answer = await api.searchRowArt(board.id, at, words, more, settings);
    if (!answer || !keepFound(board, at, answer.art)) {
      showInfo("Safe Search stopped a search", {
        description: "It was looking without Safe Search. Search again with it on.",
      });
      return;
    }
    const { art, from, ended, trouble } = answer;
    if (more && art.length > from) {
      useThemed.setState({ added: { board: board.id, row: at, from } });
    } else if (more && trouble.length === 0) {
      // Otherwise there may well be more, on a site that couldn't be asked.
      showInfo(ended ? "No more pictures to find" : "Nothing new this time", {
        description: ended
          ? "Try other words, or look on a site."
          : "Find more again to look further.",
      });
    }
    showTrouble(trouble);
  } catch (error) {
    showError("Couldn't search for the art", error);
  }
}

/** The pictures on their way, by their ids. */
const fetching = new Set<number>();

/** Gets the whole of the picture `id` that was found for row `at`, to see it large. One that
 * failed is tried again. */
export async function viewFound(at: number, id: number) {
  const { board, full } = useThemed.getState();
  if (!board || full[id] || fetching.has(id)) return;
  const show = (art: FullArt | null) =>
    useThemed.setState((state) => ({ full: { ...state.full, [id]: art } }));
  fetching.add(id);
  try {
    show(await api.viewFoundArt(board.id, at, id));
  } catch {
    // The preview says so, by the small picture.
    show(null);
  } finally {
    fetching.delete(id);
  }
}

/** Saves the picture `id` that was found for row `at` as its art. Whether it did. */
export async function pickFound(at: number, id: number): Promise<boolean> {
  const { board } = useThemed.getState();
  const { settings } = useSettings.getState();
  if (!board || !settings) return false;
  try {
    const row = await api.pickFoundArt(board.id, at, id, settings);
    const { pick } = row;
    if (pick) {
      useThemed.setState(({ chosen }) => ({
        chosen: {
          ...chosen,
          [board.id]: { ...chosen[board.id], [at]: { id, version: pick.version } },
        },
      }));
    }
    replaceRow(board.id, at, row);
    return true;
  } catch (error) {
    showError("Couldn't save the picture", error);
    return false;
  }
}

/** Opens the page of the picture `id` that was found for row `at`, to see it in full, or save a
 * larger copy. */
export async function openFound(at: number, id: number) {
  const { board } = useThemed.getState();
  const { settings } = useSettings.getState();
  if (!board || !settings) return;
  try {
    await api.openFoundArt(board.id, at, id, settings, onThemedArt);
  } catch (error) {
    showError("Couldn't open the page", error);
  }
}

/** Looks for `wish` on `site`, in the finder window, to be the art of row `at`. */
export async function findThemedArt(at: number, wish: string, site: ThemedSite) {
  const { board } = useThemed.getState();
  const row = board?.rows[at];
  const words = wish.trim();
  if (!board || !row || !words) return;
  await rememberWish(row, at, words);
  // As they are now that it's searched for.
  const { settings } = useSettings.getState();
  if (!settings) return;
  try {
    await api.findThemedArt(board.id, at, words, site, settings, onThemedArt);
  } catch (error) {
    showError("Couldn't open the search", error);
  }
}

/** Opens the page a row's art was saved from. */
export async function openBoardPage(at: number) {
  const { board } = useThemed.getState();
  if (!board) return;
  try {
    await api.openBoardPage(board.id, at);
  } catch (error) {
    showError("Couldn't open the page", error);
  }
}

/** Copies who made each picture and where it's from: with the artist that clicking the button,
 * and so leaving the field, has only now begun to save. */
export async function copyCredits() {
  const { board } = useThemed.getState();
  if (!board) return;
  await crediting;
  try {
    await navigator.clipboard.writeText(await api.boardCredits(board.id));
    showSuccess("Copied the credits");
  } catch (error) {
    showError("Couldn't copy the credits", error);
  }
}

export async function sendBoard() {
  const { board } = useThemed.getState();
  if (!board) return;
  await send(
    // Waited for in here, where the button already shows it's sending.
    async (settings) => {
      await crediting;
      return api.sendBoardToCardAnvil(board.id, settings);
    },
    "Split the deck's list in two, and send each.",
  );
}

/** What became of an image the user saved in the finder window. */
export function onThemedArt(event: ThemedEvent) {
  switch (event.event) {
    case "fetching":
      showLoading(
        event.page ? "Downloading the images on the page…" : `Saving the art for ${event.name}…`,
        FOUND_TOAST,
      );
      break;
    case "saved":
      replaceRow(event.board, event.row, event.saved);
      showSuccess(`Saved the art for ${event.saved.nickname || event.saved.name}`, {
        id: FOUND_TOAST,
      });
      break;
    case "choose":
      // The dialog shows them; the spinner has nothing left to say.
      toaster.dismiss(FOUND_TOAST);
      useRun.setState({
        pageImages: { token: event.token, face: event.name, images: event.images, themed: true },
      });
      break;
    case "noImages":
      showInfo("No image on this page is large enough", { id: FOUND_TOAST });
      break;
    case "failed":
      showError("Couldn't save the image", event.message, { id: FOUND_TOAST });
      break;
  }
}

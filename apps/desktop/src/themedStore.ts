import { create } from "zustand";

import { api } from "@/api";
import type { Board } from "@/bindings/Board";
import type { BoardRow } from "@/bindings/BoardRow";
import type { BoardSummary } from "@/bindings/BoardSummary";
import type { RowEdit } from "@/bindings/RowEdit";
import type { Theme } from "@/bindings/Theme";
import type { ThemedEvent } from "@/bindings/ThemedEvent";
import type { ThemedSite } from "@/bindings/ThemedSite";
import { showError, showInfo, showLoading, showSuccess } from "@/notify";
import { FOUND_TOAST, send, useRun, useSettings } from "@/store";
import { toaster } from "@mtg-art/ui/toaster";

// --- Themed decks: boards the Rust side keeps, a file each --------------------

interface ThemedState {
  /** Whether themed decks are shown in place of the downloader. */
  shown: boolean;
  /** The user's themed decks; `null` until they're read. */
  boards: BoardSummary[] | null;
  /** The one that's open. */
  board: Board | null;
}

export const useThemed = create<ThemedState>()(() => ({
  shown: false,
  boards: null,
  board: null,
}));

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

/** Looks for `wish` on `site`, in the finder window, to be the art of row `at`. Words the row
 * hadn't been searched for before become its first wish, so they're there next time. */
export async function findThemedArt(at: number, wish: string, site: ThemedSite) {
  const { board } = useThemed.getState();
  const { settings } = useSettings.getState();
  const row = board?.rows[at];
  const words = wish.trim();
  if (!board || !row || !settings || !words) return;
  const known = row.wishes.some(({ name, aliases }) => name === words || aliases.includes(words));
  if (!known) {
    await editRow(at, { wishes: [{ name: words, kind: null, aliases: [] }, ...row.wishes] });
  }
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

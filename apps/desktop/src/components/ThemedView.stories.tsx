import type { Meta, StoryObj } from "@storybook/react-vite";
import { open } from "@tauri-apps/plugin-dialog";
import { expect, mocked, screen, userEvent, waitFor, within } from "storybook/test";

import { defaultSettings } from "@/__fixtures__/settings";
import {
  foundArt,
  hyrule,
  pickedRow,
  summaries,
  unknownRow,
  wantedRow,
} from "@/__fixtures__/themed";
import { api } from "@/api";
import { useThemed } from "@/themedStore";

import { ThemedView } from "./ThemedView";

const meta = {
  component: ThemedView,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof ThemedView>;

export default meta;
type Story = StoryObj<typeof meta>;

/** The first time: a form to start a deck, and none yet. */
export const NoDecks: Story = {
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("No themed decks yet")).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Start the deck" })).toBeDisabled();
  },
};

/** The decks there are: opening one, and removing one after being asked. */
export const Decks: Story = {
  beforeEach: () => {
    mocked(api.listBoards).mockResolvedValue(summaries);
  },
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("Art for 34 of 103")).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Remove Termina from this list" }));
    await expect(api.deleteBoard).not.toHaveBeenCalled();
    await userEvent.click(canvas.getByRole("button", { name: "Remove Termina" }));
    await expect(api.deleteBoard).toHaveBeenCalledWith("18a1-3c");
    await userEvent.click(canvas.getByRole("button", { name: "Open Hyrule" }));
    await expect(await canvas.findByRole("heading", { name: "Hyrule" })).toBeVisible();
  },
};

/** Starting one from a file, which names it if nothing else does. */
export const StartsFromAFile: Story = {
  beforeEach: () => {
    mocked(open).mockResolvedValue("/home/user/Hyrule.csv");
    mocked(api.readCardList).mockResolvedValue({ text: "Card Name,Nickname", name: "Hyrule" });
  },
  play: async ({ canvas }) => {
    await userEvent.type(canvas.getByLabelText("Theme"), "The Legend of Zelda");
    await userEvent.type(canvas.getByLabelText("Word to search with"), "zelda");
    await userEvent.click(canvas.getByRole("button", { name: "Open a file…" }));
    await waitFor(() => expect(canvas.getByLabelText("Cards")).toHaveValue("Card Name,Nickname"));
    await expect(canvas.getByLabelText("Deck's name")).toHaveValue("");
    await expect(canvas.getByText(/or else its file's: Hyrule\.$/)).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Start the deck" }));
    await expect(api.createBoard).toHaveBeenCalledWith(
      "Card Name,Nickname",
      "",
      "Hyrule",
      { name: "The Legend of Zelda", search: "zelda", leaveOut: "", wikis: "" },
      defaultSettings,
    );
    await expect(await canvas.findByRole("heading", { name: "Hyrule" })).toBeVisible();
  },
};

/** A list it can't read is kept in the form, to correct. */
export const UnreadableList: Story = {
  beforeEach: () => {
    mocked(api.createBoard).mockRejectedValue("There are no cards in this list");
  },
  play: async ({ canvas }) => {
    await userEvent.type(canvas.getByLabelText("Cards"), "Sideboard");
    await userEvent.click(canvas.getByRole("button", { name: "Start the deck" }));
    const message = await screen.findByText("There are no cards in this list");
    await waitFor(() => expect(message).toBeVisible());
    await expect(canvas.getByLabelText("Cards")).toHaveValue("Sideboard");
    await expect(canvas.getByRole("button", { name: "Start the deck" })).toBeEnabled();
  },
};

/** An open deck, with a row in each state: wanting art, picked, small and uncredited, keeping
 * Magic's art, and a name no card has. */
export const Deck: Story = {
  beforeEach: () => {
    useThemed.setState({ board: hyrule });
  },
  play: async ({ canvas }) => {
    const rows = canvas.getAllByRole("listitem");
    await expect(rows).toHaveLength(5);
    await expect(within(rows[1]!).getByText("Prints well, 1409 DPI")).toBeVisible();
    await expect(within(rows[2]!).getByText("Small, 261 DPI")).toBeVisible();
    await expect(within(rows[3]!).getByText("Keeps Magic's own art.")).toBeVisible();
    await expect(within(rows[4]!).getByText(/^No card has this name/)).toBeVisible();

    await userEvent.click(canvas.getByText("To find 2"));
    await waitFor(() => expect(canvas.getAllByRole("listitem")).toHaveLength(2));
    await userEvent.click(canvas.getByRole("button", { name: "Send to Card Anvil" }));
    await expect(api.sendBoardToCardAnvil).toHaveBeenCalledWith(hyrule.id, defaultSettings);
  },
};

/** Searching for every card's art: pictures come in for one at a time, and a site that couldn't
 * be searched is named at the end. */
export const SearchesForAll: Story = {
  beforeEach: () => {
    useThemed.setState({ board: { ...hyrule, rows: [wantedRow, pickedRow, wantedRow] } });
    mocked(api.searchBoardArt).mockImplementation(async (_board, _settings, onEvent) => {
      setTimeout(() => {
        onEvent({ event: "found", row: 0, art: foundArt });
        // The user has looked for it by hand meanwhile.
        onEvent({ event: "skipped", row: 2 });
      }, 50);
      mocked(api.stopBoardSearch).mockImplementation(async () =>
        onEvent({
          event: "finished",
          trouble: [{ site: "DeviantArt", message: "it refused (HTTP 403)" }],
        }),
      );
      return [0, 2, 3];
    });
  },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Search for all" }));
    await expect(await canvas.findByText("Searched 2 of 3")).toBeVisible();
    await expect(canvas.getByText("Official")).toBeVisible();
    await expect(canvas.getAllByRole("button", { name: /^Use this for/ })).toHaveLength(3);
    await userEvent.click(canvas.getByRole("button", { name: "Stop" }));
    await expect(await canvas.findByRole("button", { name: "Search for all" })).toBeVisible();
    const message = await screen.findByText("DeviantArt: it refused (HTTP 403).");
    await waitFor(() => expect(message).toBeVisible());
    // What it had found stays.
    await expect(canvas.getAllByRole("button", { name: /^Use this for/ })).toHaveLength(3);
  },
};

/** Searching for one card in the user's words, and saving one of the pictures: the rest are
 * then put away, but still there. */
export const PicksAFoundPicture: Story = {
  beforeEach: () => {
    useThemed.setState({ board: { ...hyrule, rows: [wantedRow] } });
    mocked(api.searchRowArt).mockResolvedValue({ art: foundArt, trouble: [] });
    mocked(api.pickFoundArt).mockResolvedValue({ ...wantedRow, pick: pickedRow.pick });
  },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Golden Power" }));
    await userEvent.click(canvas.getByRole("button", { name: "Search for The Triforce" }));
    await expect(api.searchRowArt).toHaveBeenCalledWith(
      hyrule.id,
      0,
      "Golden Power",
      defaultSettings,
    );
    const page = "Open the page of this one: 600 × 420, by Mary-Major, from DeviantArt";
    await userEvent.click(await canvas.findByRole("button", { name: page }));
    await expect(api.openFoundArt).toHaveBeenCalledWith(
      hyrule.id,
      0,
      3,
      defaultSettings,
      expect.any(Function),
    );
    await userEvent.click(
      canvas.getByRole("button", {
        name: "Use this for The Triforce: 2894 × 4093, by jane doe, from Danbooru",
      }),
    );
    await expect(api.pickFoundArt).toHaveBeenCalledWith(hyrule.id, 0, 2, defaultSettings);
    await expect(await canvas.findByAltText("The art picked for The Triforce")).toBeVisible();
    await expect(canvas.queryByRole("button", { name: /^Use this for/ })).toBeNull();
    await userEvent.click(canvas.getByRole("button", { name: "Other pictures for The Triforce" }));
    await expect(canvas.getAllByRole("button", { name: /^Use this for/ })).toHaveLength(3);
  },
};

/** Saying a card's art is of a place, or that the user's own words are of a creature: the
 * search goes by it. */
export const SaysWhatKind: Story = {
  beforeEach: () => {
    useThemed.setState({ board: { ...hyrule, rows: [wantedRow] } });
    mocked(api.editBoardRow).mockImplementation(async (_board, _row, edit) => ({
      ...wantedRow,
      wishes: edit.wishes ?? [],
    }));
  },
  play: async ({ canvas }) => {
    const kind = (label: string) =>
      canvas.findByRole("button", {
        name: `What kind of thing to look for, for The Triforce: ${label}`,
      });
    await userEvent.click(await kind("Item"));
    await userEvent.click(await screen.findByRole("menuitemradio", { name: "Place" }));
    await expect(api.editBoardRow).toHaveBeenCalledWith(hyrule.id, 0, {
      wishes: [{ name: "Triforce", kind: "location", aliases: ["Golden Power"] }],
    });
    await expect(await kind("Place")).toBeVisible();
    // Another name for it is of the same kind.
    await userEvent.click(canvas.getByRole("button", { name: "Golden Power" }));
    await expect(await kind("Place")).toBeVisible();

    const words = canvas.getByLabelText("What to look for, for The Triforce");
    await userEvent.clear(words);
    await expect(await kind("Anything")).toBeDisabled();
    await userEvent.type(words, "Ganon");
    await userEvent.click(await kind("Anything"));
    await userEvent.click(await screen.findByRole("menuitemradio", { name: "Creature" }));
    await expect(api.editBoardRow).toHaveBeenLastCalledWith(hyrule.id, 0, {
      wishes: [
        { name: "Ganon", kind: "creature", aliases: [] },
        { name: "Triforce", kind: "location", aliases: ["Golden Power"] },
      ],
    });
    await expect(await kind("Creature")).toBeVisible();
  },
};

/** Seeing the pictures found large, one after the other, before choosing one. */
export const LooksCloser: Story = {
  beforeEach: () => {
    useThemed.setState({
      board: { ...hyrule, rows: [wantedRow] },
      found: { [hyrule.id]: { 0: foundArt } },
    });
    mocked(api.viewFoundArt).mockImplementation(async (_board, _row, id) => {
      if (id === 2) throw new Error("It isn't there any more");
      return {
        path: `/cache/found/full-${id}.png`,
        size: { width: 1200, height: 900 },
        print: { dpi: 573, quality: "usable" },
      };
    });
    mocked(api.pickFoundArt).mockResolvedValue({ ...wantedRow, pick: pickedRow.pick });
  },
  play: async ({ canvas }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: /^See this one larger: 1441 × 1432/ }),
    );
    const dialog = within(await screen.findByRole("dialog"));
    const title = dialog.getByText("Picture 1 of 3 for The Triforce");
    await waitFor(() => expect(title).toBeVisible());
    await expect(api.viewFoundArt).toHaveBeenCalledWith(hyrule.id, 0, 1);
    await waitFor(() =>
      expect(dialog.queryByText("Loading the whole picture")).not.toBeInTheDocument(),
    );
    // As it was measured, whatever the site said.
    await expect(dialog.getByText("1200 × 900")).toBeVisible();
    await expect(dialog.getByText("573 DPI")).toBeVisible();
    // The arrow keys work before anything in it is clicked.
    await waitFor(() => expect(screen.getByRole("dialog")).toHaveFocus());
    await userEvent.keyboard("{ArrowRight}");
    await expect(dialog.getByText("Picture 2 of 3 for The Triforce")).toBeVisible();
    await userEvent.click(dialog.getByRole("button", { name: "Previous picture" }));
    await userEvent.click(dialog.getByRole("button", { name: "Previous picture" }));
    await expect(dialog.getByText("Picture 1 of 3 for The Triforce")).toBeVisible();

    await userEvent.click(dialog.getByRole("button", { name: "Next picture" }));
    await expect(await dialog.findByText(/couldn't be loaded/)).toBeVisible();
    await userEvent.click(dialog.getByRole("button", { name: "Next picture" }));
    await expect(dialog.getByText("Picture 3 of 3 for The Triforce")).toBeVisible();
    await expect(dialog.queryByText(/couldn't be loaded/)).toBeNull();
    // At the end, the arrow keys still work, and after a picture couldn't be saved.
    await userEvent.keyboard("{ArrowLeft}");
    await expect(dialog.getByText("Picture 2 of 3 for The Triforce")).toBeVisible();
    mocked(api.pickFoundArt).mockRejectedValueOnce(new Error("The disk is full"));
    await userEvent.click(dialog.getByRole("button", { name: "Use this" }));
    await screen.findByText("Couldn't save the picture");
    await userEvent.keyboard("{ArrowRight}");
    await expect(dialog.getByText("Picture 3 of 3 for The Triforce")).toBeVisible();

    await userEvent.click(dialog.getByRole("button", { name: "Use this" }));
    await expect(api.pickFoundArt).toHaveBeenLastCalledWith(hyrule.id, 0, 3, defaultSettings);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    // The magnifier that opened it is put away with the rest.
    await waitFor(() =>
      expect(canvas.getByRole("button", { name: "Other pictures for The Triforce" })).toHaveFocus(),
    );
    await expect(canvas.getByAltText("The art picked for The Triforce")).toBeVisible();
  },
};

/** A search that finds nothing says what to do next. */
export const FindsNothing: Story = {
  beforeEach: () => {
    useThemed.setState({ board: { ...hyrule, rows: [wantedRow] } });
  },
  play: async ({ canvas }) => {
    await userEvent.type(canvas.getByLabelText(/^What to look for/), "{Enter}");
    await expect(await canvas.findByText(/^Nothing found\./)).toBeVisible();
  },
};

/** How the deck is searched for: words to leave out, and where its official art is. */
export const ChangesTheSearch: Story = {
  beforeEach: () => {
    useThemed.setState({ board: hyrule });
    mocked(api.editBoard).mockImplementation(async (_id, { title = "", theme = hyrule.theme }) => ({
      ...hyrule,
      title,
      theme,
    }));
  },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Search options" }));
    const dialog = within(await screen.findByRole("dialog"));
    // The keyboard is in the dialog from the start.
    await waitFor(() => expect(dialog.getByLabelText("Deck's name")).toHaveFocus());
    await userEvent.type(dialog.getByLabelText("Deck's name"), " again");
    await userEvent.type(dialog.getByLabelText("Leave out"), "chibi");
    await userEvent.type(dialog.getByLabelText("Wikis"), "zeldawiki.wiki");
    await userEvent.click(dialog.getByRole("button", { name: "Save" }));
    await expect(api.editBoard).toHaveBeenCalledWith(hyrule.id, {
      title: "Hyrule again",
      theme: { ...hyrule.theme, leaveOut: "chibi", wikis: "zeldawiki.wiki" },
    });
    await expect(await canvas.findByRole("heading", { name: "Hyrule again" })).toBeVisible();
  },
};

/** When the change can't be saved, what was typed is still there. */
export const KeepsWhatCouldntBeSaved: Story = {
  beforeEach: () => {
    useThemed.setState({ board: hyrule });
    mocked(api.editBoard).mockRejectedValue("The disk is full.");
  },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Search options" }));
    const dialog = within(await screen.findByRole("dialog"));
    await userEvent.type(dialog.getByLabelText("Leave out"), "chibi");
    await userEvent.click(dialog.getByRole("button", { name: "Save" }));
    await expect(await screen.findByText("Couldn't save the change")).toBeInTheDocument();
    await expect(dialog.getByLabelText("Leave out")).toHaveValue("chibi");
    await waitFor(() => expect(dialog.getByRole("button", { name: "Save" })).toBeEnabled());
  },
};

/** Correcting a name no card has. Its card has another face, whose row comes at the end, and is
 * shown beside it. */
export const CorrectsACard: Story = {
  beforeEach: () => {
    useThemed.setState({ board: { ...hyrule, rows: [unknownRow, { ...pickedRow, card: 5 }] } });
    const corrected = { ...unknownRow, name: "Sol Ring", face: wantedRow.face };
    mocked(api.correctBoardCard).mockResolvedValue({
      ...hyrule,
      rows: [corrected, { ...pickedRow, card: 5 }, { ...corrected, nickname: "Its back" }],
    });
  },
  play: async ({ canvas }) => {
    const correct = canvas.getByRole("button", { name: "Correct it" });
    await expect(correct).toBeDisabled();
    const right = canvas.getByLabelText("The right name for Sol Rign");
    await userEvent.clear(right);
    await userEvent.type(right, "Sol Ring");
    await userEvent.click(correct);
    await expect(api.correctBoardCard).toHaveBeenCalledWith(
      hyrule.id,
      0,
      "Sol Ring",
      defaultSettings,
    );
    await waitFor(() => expect(canvas.getAllByRole("listitem")).toHaveLength(3));
    await expect(within(canvas.getAllByRole("listitem")[1]!).getByText("Its back")).toBeVisible();
  },
};

/** Looking for a row's art on a site: another of its names; then the art the user saved
 * there arrives. */
export const FindsArt: Story = {
  beforeEach: () => {
    useThemed.setState({ board: { ...hyrule, rows: [wantedRow] } });
    mocked(api.findThemedArt).mockImplementation(
      async (board, row, _wish, _site, _settings, onEvent) => {
        onEvent({ event: "fetching", name: "The Triforce", page: false });
        onEvent({ event: "saved", board, row, saved: { ...wantedRow, pick: pickedRow.pick } });
      },
    );
  },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Golden Power" }));
    await userEvent.click(canvas.getByRole("button", { name: "Look on a site for The Triforce" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: "ArtStation" }));
    await expect(api.findThemedArt).toHaveBeenCalledWith(
      hyrule.id,
      0,
      "Golden Power",
      "artstation",
      defaultSettings,
      expect.any(Function),
    );
    // One of the row's own names: there's nothing to remember.
    await expect(api.editBoardRow).not.toHaveBeenCalled();
    await expect(await canvas.findByAltText("The art picked for The Triforce")).toBeVisible();
  },
};

/** Words of the user's own are kept as the row's first wish. */
export const RemembersNewWords: Story = {
  beforeEach: () => {
    useThemed.setState({ board: { ...hyrule, rows: [wantedRow] } });
    mocked(api.editBoardRow).mockImplementation(async (_board, _row, edit) => ({
      ...wantedRow,
      wishes: edit.wishes ?? [],
    }));
  },
  play: async ({ canvas }) => {
    const words = canvas.getByLabelText("What to look for, for The Triforce");
    await userEvent.clear(words);
    const look = () => canvas.getByRole("button", { name: "Look on a site for The Triforce" });
    await expect(look()).toBeDisabled();
    await expect(canvas.getByRole("button", { name: "Search for The Triforce" })).toBeDisabled();
    await userEvent.type(words, "Triforce relief");
    await userEvent.click(look());
    await userEvent.click(await screen.findByRole("menuitem", { name: "Google Images" }));
    await waitFor(() => expect(api.findThemedArt).toHaveBeenCalled());
    await expect(api.editBoardRow).toHaveBeenCalledWith(hyrule.id, 0, {
      wishes: [{ name: "Triforce relief", kind: null, aliases: [] }, ...wantedRow.wishes],
    });
  },
};

/** Art picked before the user chose to keep Magic's own isn't shown or counted. */
export const KeepsMagicsArtAfterAll: Story = {
  beforeEach: () => {
    useThemed.setState({
      board: { ...hyrule, rows: [{ ...pickedRow, idea: "keepOriginal" }] },
    });
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Keeps Magic's own art.")).toBeVisible();
    await expect(canvas.getByText("Picked 0")).toBeVisible();
    await expect(canvas.queryByAltText("The art picked for Hyrule Castle")).toBeNull();
    await expect(canvas.getByRole("button", { name: "Copy credits" })).toBeDisabled();
  },
};

/** Another picture in the place of the last, under the same file name: it's shown, with its
 * own artist. */
export const ReplacesArt: Story = {
  beforeEach: () => {
    useThemed.setState({ board: { ...hyrule, rows: [pickedRow] } });
    mocked(api.findThemedArt).mockImplementation(
      async (board, row, _wish, _site, _settings, onEvent) => {
        const pick = pickedRow.pick && { ...pickedRow.pick, artist: "", version: 2 };
        onEvent({ event: "saved", board, row, saved: { ...pickedRow, pick } });
      },
    );
  },
  play: async ({ canvas }) => {
    const shown = () => canvas.getByAltText("The art picked for Hyrule Castle").getAttribute("src");
    const before = shown();
    await userEvent.click(canvas.getByRole("button", { name: "Look on a site for Hyrule Castle" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: "Google Images" }));
    await waitFor(() => expect(shown()).not.toBe(before));
    await expect(canvas.getByLabelText("Who made the art for Hyrule Castle")).toHaveValue("");
  },
};

/** Copying the credits straight after typing an artist waits for that to be saved. */
export const CopiesTheArtistJustTyped: Story = {
  beforeEach: () => {
    useThemed.setState({ board: { ...hyrule, rows: [pickedRow] } });
    mocked(api.creditBoardRow).mockImplementation(async (_board, _row, artist) => {
      await expect(api.boardCredits).not.toHaveBeenCalled();
      await new Promise((resolve) => setTimeout(resolve, 100));
      await expect(api.boardCredits).not.toHaveBeenCalled();
      return { ...pickedRow, pick: pickedRow.pick && { ...pickedRow.pick, artist } };
    });
  },
  play: async ({ canvas }) => {
    const artist = canvas.getByLabelText("Who made the art for Hyrule Castle");
    await userEvent.clear(artist);
    await userEvent.type(artist, "Mary Major");
    await userEvent.click(canvas.getByRole("button", { name: "Copy credits" }));
    await waitFor(() => expect(api.boardCredits).toHaveBeenCalledWith(hyrule.id));
    await expect(artist).toHaveValue("Mary Major");
    await expect(screen.queryByText("Couldn't save the artist")).toBeNull();
  },
};

/** Sending the deck waits for that too, and can't be asked for twice meanwhile. */
export const SendsTheArtistJustTyped: Story = {
  beforeEach: () => {
    useThemed.setState({ board: { ...hyrule, rows: [pickedRow] } });
    mocked(api.creditBoardRow).mockImplementation(async (_board, _row, artist) => {
      await new Promise((resolve) => setTimeout(resolve, 100));
      await expect(api.sendBoardToCardAnvil).not.toHaveBeenCalled();
      return { ...pickedRow, pick: pickedRow.pick && { ...pickedRow.pick, artist } };
    });
  },
  play: async ({ canvas }) => {
    await userEvent.type(canvas.getByLabelText("Who made the art for Hyrule Castle"), " Jr");
    await userEvent.dblClick(canvas.getByRole("button", { name: "Send to Card Anvil" }));
    await waitFor(() => expect(api.sendBoardToCardAnvil).toHaveBeenCalled());
    await expect(api.sendBoardToCardAnvil).toHaveBeenCalledTimes(1);
    await expect(screen.queryByText("Couldn't save the artist")).toBeNull();
  },
};

/** Saying who made a picture. */
export const CreditsTheArtist: Story = {
  beforeEach: () => {
    useThemed.setState({ board: { ...hyrule, rows: [pickedRow] } });
    mocked(api.creditBoardRow).mockImplementation(async (_board, _row, artist) => ({
      ...pickedRow,
      pick: pickedRow.pick && { ...pickedRow.pick, artist },
    }));
  },
  play: async ({ canvas }) => {
    const artist = canvas.getByLabelText("Who made the art for Hyrule Castle");
    await userEvent.clear(artist);
    await userEvent.type(artist, "Mary Major");
    await userEvent.tab();
    await expect(api.creditBoardRow).toHaveBeenCalledTimes(1);
    await expect(api.creditBoardRow).toHaveBeenCalledWith(
      hyrule.id,
      0,
      "Mary Major",
      defaultSettings,
    );
  },
};

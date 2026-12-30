import type { Meta, StoryObj } from "@storybook/react-vite";
import { open } from "@tauri-apps/plugin-dialog";
import { expect, mocked, screen, userEvent, waitFor, within } from "storybook/test";

import { defaultSettings } from "@/__fixtures__/settings";
import { hyrule, pickedRow, summaries, wantedRow } from "@/__fixtures__/themed";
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
      { name: "The Legend of Zelda", search: "zelda" },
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

/** Looking for a row's art: another of its names, on a site; then the art the user saved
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
    await userEvent.click(canvas.getByRole("button", { name: "Find art for The Triforce" }));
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
    await expect(canvas.getByRole("button", { name: "Find art for The Triforce" })).toBeDisabled();
    await userEvent.type(words, "Triforce relief");
    await userEvent.click(canvas.getByRole("button", { name: "Find art for The Triforce" }));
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
    await userEvent.click(canvas.getByRole("button", { name: "Find art for Hyrule Castle" }));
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

import { Box } from "@chakra-ui/react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { open } from "@tauri-apps/plugin-dialog";
import { expect, fireEvent, mocked, screen, userEvent, waitFor, within } from "storybook/test";

import { defaultSettings } from "@/__fixtures__/settings";
import {
  foundArt,
  hyrule,
  pickedRow,
  smallRow,
  summaries,
  unknownRow,
  wantedRow,
} from "@/__fixtures__/themed";
import { api } from "@/api";
import { useSettings } from "@/store";
import { useThemed, useThemedLayout } from "@/themedStore";

import { SettingsDrawer } from "./SettingsDrawer";
import { ThemedView } from "./ThemedView";

const meta = {
  component: ThemedView,
  parameters: { layout: "fullscreen" },
  // As tall as the window, as it is in the app: its lists scroll, rather than the page.
  decorators: (Story) => (
    <Box h="100vh">
      <Story />
    </Box>
  ),
} satisfies Meta<typeof ThemedView>;

export default meta;
type Story = StoryObj<typeof meta>;
type Canvas = Parameters<NonNullable<Story["play"]>>[0]["canvas"];

/** The open deck's cards, in the list beside its art. */
const cards = (canvas: Canvas) =>
  within(canvas.getByRole("navigation", { name: "Cards" })).queryAllByRole("listitem");

const openCard = (canvas: Canvas, name: RegExp) =>
  userEvent.click(
    within(canvas.getByRole("navigation", { name: "Cards" })).getByRole("button", { name }),
  );

/** The pictures there are for the open card. */
const pictures = (canvas: Canvas) =>
  within(canvas.getByRole("region", { name: "Pictures" }))
    .queryAllByRole("button")
    .filter((button) => button.hasAttribute("aria-pressed"));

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
      { name: "The Legend of Zelda", search: "zelda", leaveOut: "", wikis: "", shape: null },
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

/** A deck with a card in each state: its own art, picked, kept, and a name no card has. */
export const Deck: Story = {
  beforeEach: () => {
    useThemed.setState({ board: hyrule });
  },
  play: async ({ canvas }) => {
    await expect(cards(canvas)).toHaveLength(5);
    // It opens on the first that needs art.
    await expect(canvas.getByRole("heading", { name: "The Triforce" })).toBeVisible();
    await expect(canvas.getByText("No pictures yet")).toBeVisible();
    await openCard(canvas, /^Hyrule Castle/);
    await expect(canvas.getByText("Prints well, 1409 DPI")).toBeVisible();
    await openCard(canvas, /^Kokiri Forest/);
    await expect(canvas.getByText("Small, 261 DPI")).toBeVisible();
    await expect(canvas.getByText("Not decided")).toBeVisible();
    await openCard(canvas, /^Swamp/);
    await expect(canvas.getByText("Keeps Magic's own art")).toBeVisible();
    await openCard(canvas, /^Tingle Tuner/);
    await expect(canvas.getByText(/^No card has this name/)).toBeVisible();

    await userEvent.click(canvas.getByText("To find 2"));
    await waitFor(() => expect(cards(canvas)).toHaveLength(2));
    await userEvent.click(canvas.getByRole("button", { name: "Send to Card Anvil" }));
    await expect(api.sendBoardToCardAnvil).toHaveBeenCalledWith(hyrule.id, defaultSettings);
  },
};

/** The cards in another order, or grouped by what they show, as they still are the next time. */
export const SortsAndGroups: Story = {
  beforeEach: () => {
    useThemed.setState({ board: hyrule });
  },
  play: async ({ canvas }) => {
    const names = () => cards(canvas).map((card) => card.textContent);
    await userEvent.click(canvas.getByRole("button", { name: "Sort: Deck order" }));
    await userEvent.click(await screen.findByRole("menuitemradio", { name: "Theme name" }));
    await waitFor(() => expect(names()[0]).toMatch(/^Hyrule Castle/));
    await expect(names().at(-1)).toMatch(/^The Triforce/);

    await userEvent.click(canvas.getByText("Groups"));
    const items = await canvas.findByRole("region", { name: "Items" });
    await expect(within(items).getAllByRole("listitem")).toHaveLength(2);
    await expect(within(items).getByText("2 to find")).toBeVisible();
    const places = canvas.getByRole("region", { name: "Places" });
    await expect(within(places).getByText("All done")).toBeVisible();
    await expect(canvas.getByRole("region", { name: "No category" })).toBeVisible();

    // One group is put away, and the open card with it: Tab still finds a card.
    await userEvent.click(within(items).getByRole("button", { name: /^Items/ }));
    await expect(within(items).queryAllByRole("listitem")).toHaveLength(0);
    await expect(cards(canvas)).toHaveLength(3);
    const reached = within(places).getByRole("button", { name: /^Hyrule Castle/ });
    await expect(reached).toHaveAttribute("tabindex", "0");
    reached.focus();
    await userEvent.keyboard("{ArrowUp}");
    await expect(within(places).getByRole("button", { name: /^Places/ })).toHaveFocus();
    await expect(useThemedLayout.getState()).toMatchObject({ mode: "groups", sort: "name" });
  },
};

/** Dragging the line between the preview and the pictures: there's room for up to four side by side,
 * and never fewer than two. */
export const MakesRoomForPictures: Story = {
  beforeEach: () => {
    const many = Array.from({ length: 9 }, (_, i) => ({ ...foundArt[i % 3]!, id: i + 1 }));
    useThemed.setState({
      board: { ...hyrule, rows: [wantedRow, pickedRow] },
      found: { [hyrule.id]: { 0: many } },
    });
  },
  play: async ({ canvas }) => {
    const line = canvas.getByRole("separator", { name: "Resize the preview and the pictures" });
    const columns = () =>
      new Set(pictures(canvas).map((picture) => Math.round(picture.getBoundingClientRect().left)))
        .size;
    await waitFor(() => expect(columns()).toBe(2));
    line.focus();
    await userEvent.keyboard("{Home}");
    // As many as this window has room for.
    await waitFor(() => expect(columns()).toBeGreaterThan(2));
    await expect(columns()).toBeLessThanOrEqual(4);
    const { artWidth } = useThemedLayout.getState();
    await expect(artWidth).toBeGreaterThan(400);
    // Neither does pressing the line without moving it, nor another card.
    fireEvent.pointerDown(line, { button: 0, pointerId: 1, clientX: 400, clientY: 300 });
    fireEvent.pointerUp(line, { button: 0, pointerId: 1, clientX: 400, clientY: 300 });
    await expect(useThemedLayout.getState().artWidth).toBe(artWidth);
    await openCard(canvas, /^Hyrule Castle/);
    await openCard(canvas, /^The Triforce/);
    await expect(columns()).toBeGreaterThan(2);
    // `userEvent` sends none once a press is prevented, as it is here. A browser does.
    await fireEvent.dblClick(line);
    await waitFor(() => expect(columns()).toBe(2));
    await expect(useThemedLayout.getState().artWidth).toBe(380);
    await expect(pictures(canvas)).toHaveLength(9);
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
    await expect(canvas.getByText("1 official")).toBeVisible();
    await expect(canvas.getByRole("button", { name: /^Wiki, .*official art$/ })).toBeVisible();
    await expect(pictures(canvas)).toHaveLength(3);
    await expect(cards(canvas)[0]).toHaveTextContent("3 found");
    await userEvent.click(canvas.getByRole("button", { name: "Stop" }));
    await expect(await canvas.findByRole("button", { name: "Search for all" })).toBeVisible();
    const message = await screen.findByText("DeviantArt: it refused (HTTP 403).");
    await waitFor(() => expect(message).toBeVisible());
    // What it had found stays.
    await expect(pictures(canvas)).toHaveLength(3);
  },
};

/** Searching for one card in the user's words, and saving one of the pictures: it's marked
 * among the rest, which are still there. */
export const PicksAFoundPicture: Story = {
  beforeEach: () => {
    useThemed.setState({ board: { ...hyrule, rows: [wantedRow] } });
    mocked(api.searchRowArt).mockResolvedValue({
      art: foundArt,
      from: 0,
      ended: false,
      trouble: [],
    });
    mocked(api.pickFoundArt).mockResolvedValue({ ...wantedRow, pick: pickedRow.pick });
  },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Golden Power" }));
    await userEvent.click(canvas.getByRole("button", { name: "Search for The Triforce" }));
    await expect(api.searchRowArt).toHaveBeenCalledWith(
      hyrule.id,
      0,
      "Golden Power",
      false,
      defaultSettings,
    );
    const small = "DeviantArt, 274 DPI, 600 × 420, by Mary-Major";
    await userEvent.click(await canvas.findByRole("button", { name: small }));
    await userEvent.click(canvas.getByRole("button", { name: "Open its page" }));
    await expect(api.openFoundArt).toHaveBeenCalledWith(
      hyrule.id,
      0,
      3,
      defaultSettings,
      expect.any(Function),
    );
    await userEvent.click(
      canvas.getByRole("button", {
        name: "Danbooru, 1382 DPI, 2894 × 4093, by jane doe",
      }),
    );
    const use = canvas.getByRole("button", { name: "Use this picture for The Triforce" });
    await userEvent.click(use);
    await expect(api.pickFoundArt).toHaveBeenCalledWith(hyrule.id, 0, 2, defaultSettings);
    await expect(await canvas.findByAltText("The art picked for The Triforce")).toBeVisible();
    await expect(pictures(canvas)).toHaveLength(3);
    await expect(
      pictures(canvas).filter((it) => it.textContent?.startsWith("Picked")),
    ).toHaveLength(1);
    // The button keeps the focus, for the arrow keys to go on from there.
    await expect(use).toHaveFocus();
    await expect(use).toHaveAccessibleName("Picked for The Triforce");
    await userEvent.click(use);
    await expect(api.pickFoundArt).toHaveBeenCalledTimes(1);
    // Its page still opens where a larger copy can be saved from it.
    await userEvent.click(canvas.getByRole("button", { name: "Open its page" }));
    await expect(api.openFoundArt).toHaveBeenLastCalledWith(
      hyrule.id,
      0,
      2,
      defaultSettings,
      expect.any(Function),
    );
    await expect(api.openBoardPage).not.toHaveBeenCalled();
    await userEvent.keyboard("{ArrowRight}");
    await expect(canvas.getByText("Picture 3 of 3")).toBeVisible();
    await expect(use).toHaveAccessibleName("Use this picture for The Triforce");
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

/** A card that wants another shape than its deck does. */
export const WantsAnotherShape: Story = {
  beforeEach: () => {
    const theme = { ...hyrule.theme, shape: "tall" as const };
    // Its own is the deck's too.
    const rows = [wantedRow, { ...pickedRow, shape: "tall" as const }];
    useThemed.setState({ board: { ...hyrule, theme, rows } });
    mocked(api.editBoardRow).mockImplementation(async (_board, _row, edit) => ({
      ...wantedRow,
      shape: edit.shape ?? "deck",
    }));
  },
  play: async ({ canvas }) => {
    const menu = (name: string) => canvas.findByRole("button", { name });
    await openCard(canvas, /^Hyrule Castle/);
    await expect(await menu("Shape to look for, for Hyrule Castle: Tall")).toBeVisible();
    await openCard(canvas, /^The Triforce/);
    await userEvent.click(await menu("Shape to look for, for The Triforce: Tall"));
    await expect(await screen.findByRole("menuitemradio", { name: /^Tall/ })).toBeChecked();
    await userEvent.click(screen.getByRole("menuitemradio", { name: /^Wide/ }));
    await expect(api.editBoardRow).toHaveBeenCalledWith(hyrule.id, 0, { shape: "wide" });
    await expect(await menu("Shape to look for, for The Triforce: Wide")).toBeVisible();

    await userEvent.click(canvas.getByRole("button", { name: "Search for The Triforce" }));
    await expect(await canvas.findByText("Nothing wide found")).toBeVisible();
    await userEvent.click(await menu("Shape to look for, for The Triforce: Wide"));
    await userEvent.click(await screen.findByRole("menuitemradio", { name: "Any shape" }));
    await expect(await menu("Shape to look for, for The Triforce: Any shape")).toBeVisible();
    // It hasn't been searched for in any shape yet.
    await expect(canvas.getByText("Nothing wide found")).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Search for The Triforce" }));
    await expect(await canvas.findByText("Nothing found")).toBeVisible();
  },
};

/** Finding more than the first search showed: it's added after the rest and brought into view, until
 * there's no more. */
export const FindsMore: Story = {
  beforeEach: () => {
    const many = Array.from({ length: 12 }, (_, i) => ({ ...foundArt[0]!, id: i + 1 }));
    const more = [...many, { ...foundArt[1]!, id: 13 }];
    const evenMore = [...more, { ...foundArt[2]!, id: 14 }];
    useThemed.setState({ board: { ...hyrule, rows: [pickedRow] } });
    mocked(api.searchRowArt)
      .mockResolvedValueOnce({ art: many, from: 0, ended: false, trouble: [] })
      .mockResolvedValueOnce({ art: more, from: 12, ended: false, trouble: [] })
      .mockResolvedValueOnce({ art: more, from: 13, ended: true, trouble: [] })
      .mockResolvedValue({ art: evenMore, from: 13, ended: true, trouble: [] });
  },
  play: async ({ canvas }) => {
    const button = canvas.getByRole("button", { name: /^Find more for/ });
    await expect(button).toBeDisabled();
    await userEvent.click(canvas.getByRole("button", { name: /^Search for (?!all)/ }));
    await waitFor(() => expect(button).toBeEnabled());
    // With the card's art, which is still what's shown.
    await expect(pictures(canvas)).toHaveLength(13);
    await expect(canvas.getByAltText("The art picked for Hyrule Castle")).toBeVisible();
    await userEvent.click(button);
    await expect(api.searchRowArt).toHaveBeenLastCalledWith(
      hyrule.id,
      0,
      expect.any(String),
      true,
      defaultSettings,
    );
    const added = await canvas.findByRole("button", { name: /2894 × 4093/ });
    await waitFor(() => expect(isInView(added)).toBe(true));
    await expect(pictures(canvas)).toHaveLength(14);
    await userEvent.click(button);
    const message = await screen.findByText("No more pictures to find");
    await waitFor(() => expect(message).toBeVisible());
    // It can be pressed again without going back to it.
    await expect(button).toHaveFocus();

    // Those that aren't shown are at least told of.
    await userEvent.click(canvas.getByRole("button", { name: /^Show:/ }));
    await userEvent.click(await screen.findByRole("menuitemradio", { name: /^Tall/ }));
    await userEvent.click(button);
    const hidden = await screen.findByText("Found 1 more, in other shapes than tall");
    await waitFor(() => expect(hidden).toBeVisible());

    // A site that couldn't be asked may have more.
    mocked(api.searchRowArt).mockResolvedValue({
      art: await api
        .searchRowArt(hyrule.id, 0, "", true, defaultSettings)
        .then((found) => found?.art ?? []),
      from: 14,
      ended: false,
      trouble: [{ site: "Danbooru", message: "it couldn't be reached" }],
    });
    await userEvent.click(button);
    const trouble = await screen.findByText("Danbooru: it couldn't be reached.");
    await waitFor(() => expect(trouble).toBeVisible());
    await expect(screen.queryByText("Nothing new this time")).toBeNull();
  },
};

/** Pictures that were added, but weren't shown, have no say in where the next search's are opened. */
export const StartsAtTheTop: Story = {
  beforeEach: () => {
    const wide = Array.from({ length: 6 }, (_, i) => ({ ...foundArt[0]!, id: i + 1 }));
    const tall = Array.from({ length: 16 }, (_, i) => ({ ...foundArt[1]!, id: i + 101 }));
    useThemed.setState({
      board: { ...hyrule, rows: [wantedRow] },
      found: { [hyrule.id]: { 0: wide } },
    });
    mocked(api.searchRowArt)
      .mockResolvedValueOnce({
        art: [...wide, { ...foundArt[0]!, id: 7 }],
        from: 6,
        ended: false,
        trouble: [],
      })
      .mockResolvedValue({ art: tall, from: 0, ended: false, trouble: [] });
  },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: /^Show:/ }));
    await userEvent.click(await screen.findByRole("menuitemradio", { name: /^Tall/ }));
    await waitFor(() => expect(pictures(canvas)).toHaveLength(0));
    await userEvent.click(canvas.getByRole("button", { name: "Find more for The Triforce" }));
    await screen.findByText("Found 1 more, in other shapes than tall");
    await userEvent.click(canvas.getByRole("button", { name: "Search for The Triforce" }));
    await waitFor(() => expect(pictures(canvas)).toHaveLength(16));
    await expect(isInView(pictures(canvas)[0]!)).toBe(true);
  },
};

const third = () => document.querySelector<HTMLElement>("[data-picture='3']")!;

/** Another number of columns leaves the list where it was scrolled to, and the focus on its picture. */
export const KeepsItsPlace: Story = {
  beforeEach: () => {
    const many = Array.from({ length: 40 }, (_, i) => ({ ...foundArt[i % 3]!, id: i + 1 }));
    useThemed.setState({
      board: { ...hyrule, rows: [wantedRow] },
      found: { [hyrule.id]: { 0: many } },
    });
  },
  play: async ({ canvas }) => {
    await waitFor(() => expect(pictures(canvas)).toHaveLength(40));
    await userEvent.click(third());
    const before = third();
    await expect(before).toHaveFocus();
    const list = before.closest("[data-part=viewport]")!;
    list.scrollTop = 900;
    useThemedLayout.setState({ artWidth: 700 });
    // It's made anew, in another column.
    await waitFor(() => expect(before.isConnected).toBe(false));
    await expect(third()).toHaveFocus();
    // Once anything that would scroll it has.
    await new Promise((resolve) => setTimeout(resolve, 100));
    // It's still scrolled away: the browser keeps those that were in view there.
    await expect(isAbove(third(), list)).toBe(true);
  },
};

/** Whether `element` is scrolled away, above what's in view of `list`. */
const isAbove = (element: Element, list: Element) =>
  element.getBoundingClientRect().bottom <= list.getBoundingClientRect().top;

/** Whether the top of `element` is where the pictures have been scrolled to. */
function isInView(element: HTMLElement): boolean {
  const list = element.closest("[data-part=viewport]")?.getBoundingClientRect();
  const { top } = element.getBoundingClientRect();
  return list !== undefined && top >= list.top && top < list.bottom;
}

/** Showing only the pictures of one shape: it says how many there are, and offers the rest when there
 * are none. */
export const ShowsOneShape: Story = {
  beforeEach: () => {
    useThemed.setState({
      board: { ...hyrule, rows: [wantedRow, { ...wantedRow, card: 1, nickname: "Ganon" }] },
      found: { [hyrule.id]: { 0: foundArt, 1: foundArt.slice(0, 1) } },
    });
  },
  play: async ({ canvas }) => {
    const choose = async (from: string, to: RegExp) => {
      await userEvent.click(canvas.getByRole("button", { name: `Show: ${from}` }));
      await userEvent.click(await screen.findByRole("menuitemradio", { name: to }));
    };
    await expect(pictures(canvas)).toHaveLength(3);
    await choose("Any shape", /^Tall/);
    await waitFor(() => expect(pictures(canvas)).toHaveLength(1));
    await expect(pictures(canvas)[0]).toHaveAccessibleName(/2894 × 4093/);
    await expect(pictures(canvas)[0]).toHaveAttribute("aria-pressed", "true");
    await expect(canvas.getByText("1 of 3 found")).toBeVisible();
    // With one to see there's nothing to go to.
    await expect(canvas.queryByRole("button", { name: "Next picture" })).toBeNull();

    await openCard(canvas, /^Ganon/);
    await expect(canvas.getByText("The one found isn't tall")).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Show every shape" }));
    await waitFor(() => expect(pictures(canvas)).toHaveLength(1));
    await openCard(canvas, /^The Triforce/);
    await expect(pictures(canvas)).toHaveLength(3);
  },
};

/** Going through the pictures found, large, before choosing one. */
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
    mocked(api.pickFoundArt).mockRejectedValueOnce(new Error("The disk is full"));
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Picture 1 of 3")).toBeVisible();
    await expect(api.viewFoundArt).toHaveBeenCalledWith(hyrule.id, 0, 1);
    await waitFor(() =>
      expect(canvas.queryByText("Loading the whole picture")).not.toBeInTheDocument(),
    );
    // As it was measured, whatever the site said.
    await expect(canvas.getByText("1200 × 900")).toBeVisible();
    await expect(canvas.getByText("Usable, 573 DPI")).toBeVisible();
    // Only what's looked at is downloaded.
    await expect(api.viewFoundArt).toHaveBeenCalledTimes(1);

    await userEvent.click(canvas.getByRole("button", { name: "Next picture" }));
    await expect(canvas.getByText("Picture 2 of 3")).toBeVisible();
    await expect(await canvas.findByText(/couldn't be loaded/)).toBeVisible();
    await userEvent.keyboard("{ArrowRight}");
    await expect(canvas.getByText("Picture 3 of 3")).toBeVisible();
    await expect(canvas.queryByText(/couldn't be loaded/)).toBeNull();
    // From the list too, and with nothing in particular focused.
    await userEvent.click(canvas.getByRole("button", { name: /2894 × 4093/ }));
    await userEvent.keyboard("{ArrowRight}");
    await expect(canvas.getByText("Picture 3 of 3")).toBeVisible();
    // Round to the first, and back.
    await userEvent.keyboard("{ArrowRight}");
    await expect(canvas.getByText("Picture 1 of 3")).toBeVisible();
    await userEvent.keyboard("{ArrowLeft}");
    await expect(canvas.getByText("Picture 3 of 3")).toBeVisible();

    // The arrow keys still work after a picture couldn't be saved.
    const use = canvas.getByRole("button", { name: "Use this picture for The Triforce" });
    await userEvent.click(use);
    await screen.findByText("Couldn't save the picture");
    await expect(use).toHaveFocus();
    await userEvent.keyboard("{ArrowLeft}");
    await expect(canvas.getByText("Picture 2 of 3")).toBeVisible();
  },
};

/** Finding more for a card says so even when none of its pictures are of the shape that's shown, and
 * while another card is open. */
export const TellsOfHiddenPictures: Story = {
  beforeEach: () => {
    useThemed.setState({
      board: { ...hyrule, rows: [wantedRow, pickedRow] },
      found: { [hyrule.id]: { 0: foundArt.slice(0, 1) } },
    });
  },
  play: async ({ canvas }) => {
    const waiting: (() => void)[] = [];
    mocked(api.searchRowArt).mockImplementation(async () => {
      await new Promise<void>((resolve) => waiting.push(resolve));
      return { art: [foundArt[0]!, foundArt[2]!], from: 1, ended: false, trouble: [] };
    });
    await userEvent.click(canvas.getByRole("button", { name: /^Show:/ }));
    await userEvent.click(await screen.findByRole("menuitemradio", { name: /^Tall/ }));
    await waitFor(() => expect(pictures(canvas)).toHaveLength(0));
    await userEvent.click(canvas.getByRole("button", { name: "Find more for The Triforce" }));
    await waitFor(() => expect(waiting).toHaveLength(1));
    await openCard(canvas, /^Hyrule Castle/);
    for (const answer of waiting) answer();
    await expect(
      await screen.findByText("Found 1 more, in other shapes than tall"),
    ).toBeInTheDocument();
  },
};

/** A long name is cut short, in a list that's as narrow as it gets, rather than push the pictures out
 * of it. */
export const CutsLongNamesShort: Story = {
  beforeEach: () => {
    const artist = "The Very Long Name Of A Studio With Many Artists";
    useThemedLayout.setState({ artWidth: 300 });
    useThemed.setState({
      board: { ...hyrule, rows: [{ ...pickedRow, pick: { ...pickedRow.pick!, artist } }] },
      found: { [hyrule.id]: { 0: foundArt } },
    });
  },
  play: async ({ canvas }) => {
    const { right } = canvas.getByRole("region", { name: "Pictures" }).getBoundingClientRect();
    await expect(pictures(canvas)).toHaveLength(4);
    for (const picture of pictures(canvas)) {
      await expect(picture.getBoundingClientRect().right).toBeLessThan(right);
    }
  },
};

/** What's typed and being looked for is still there after a look at another card. */
export const ComesBackToACard: Story = {
  beforeEach: () => {
    useThemed.setState({ board: { ...hyrule, rows: [wantedRow, pickedRow] } });
    mocked(api.editBoardRow).mockImplementation(async (_board, _row, edit) => ({
      ...wantedRow,
      wishes: edit.wishes ?? [],
    }));
  },
  play: async ({ canvas }) => {
    const waiting: (() => void)[] = [];
    mocked(api.searchRowArt).mockImplementation(async () => {
      await new Promise<void>((resolve) => waiting.push(resolve));
      return { art: foundArt, from: 0, ended: false, trouble: [] };
    });
    await userEvent.type(canvas.getByLabelText("What to look for, for The Triforce"), " relief");
    await userEvent.click(canvas.getByRole("button", { name: "Search for The Triforce" }));
    await waitFor(() => expect(api.searchRowArt).toHaveBeenCalledTimes(1));
    await openCard(canvas, /^Hyrule Castle/);
    await expect(canvas.getByLabelText("What to look for, for Hyrule Castle")).toHaveValue(
      "Hyrule Castle",
    );
    await expect(within(cards(canvas)[0]!).getByLabelText("Searching")).toBeVisible();

    await openCard(canvas, /^The Triforce/);
    await expect(canvas.getByLabelText("What to look for, for The Triforce")).toHaveValue(
      "Triforce relief",
    );
    // It can't be asked for twice.
    await userEvent.click(canvas.getByRole("button", { name: "Search for The Triforce" }));
    await expect(api.searchRowArt).toHaveBeenCalledTimes(1);
    await openCard(canvas, /^Hyrule Castle/);
    for (const answer of waiting) answer();
    await waitFor(() => expect(cards(canvas)[0]).toHaveTextContent("3 found"));
    // The other card's aren't shown for this one.
    await expect(pictures(canvas)).toHaveLength(1);
  },
};

/** A search that finds nothing says what to do next. */
export const FindsNothing: Story = {
  beforeEach: () => {
    useThemed.setState({ board: { ...hyrule, rows: [wantedRow, pickedRow] } });
  },
  play: async ({ canvas }) => {
    await userEvent.type(canvas.getByLabelText(/^What to look for/), "{Enter}");
    await expect(await canvas.findByText("Nothing found")).toBeVisible();
    // It says so for one that has its art as well, which is still shown.
    await openCard(canvas, /^Hyrule Castle/);
    await userEvent.type(canvas.getByLabelText(/^What to look for/), "{Enter}");
    await expect(
      await canvas.findByText("Nothing found. Try other words, or look on a site."),
    ).toBeVisible();
    await expect(canvas.getByAltText("The art picked for Hyrule Castle")).toBeVisible();
  },
};

/** Turning Safe Search back on takes away what was found without it, even by a search that's
 * still going, and leaves the rest. */
export const TurnsSafeSearchBackOn: Story = {
  render: () => (
    <>
      <SettingsDrawer />
      <ThemedView />
    </>
  ),
  beforeEach: () => {
    const [safe, other] = [foundArt.slice(0, 1), foundArt.slice(1, 2)];
    const unsafe = other.map((art) => ({ ...art, nsfw: true }));
    useSettings.setState({ settings: { ...defaultSettings, allowNsfw: true } });
    useThemed.setState({
      board: {
        ...hyrule,
        rows: [wantedRow, { ...wantedRow, card: 1, nickname: "Ganon" }, { ...pickedRow, card: 2 }],
      },
      found: { [hyrule.id]: { 0: [...safe, ...unsafe], 1: unsafe } },
    });
  },
  play: async ({ canvas }) => {
    const waiting: (() => void)[] = [];
    // One is stopped, and the other's answer was already on its way.
    mocked(api.searchRowArt).mockImplementation(async (_board, at) => {
      await new Promise<void>((resolve) => waiting.push(resolve));
      const art = foundArt.map((found) => ({ ...found, nsfw: true }));
      return at === 0 ? null : { art, from: 0, ended: false, trouble: [] };
    });
    await expect(pictures(canvas)).toHaveLength(2);
    const search = canvas.getByRole("button", { name: "Search for The Triforce" });
    await userEvent.click(search);
    await openCard(canvas, /^Ganon/);
    await expect(pictures(canvas)).toHaveLength(1);
    await userEvent.click(canvas.getByRole("button", { name: "Search for Ganon" }));
    await waitFor(() => expect(waiting).toHaveLength(2));

    await userEvent.click(canvas.getByRole("button", { name: "Settings" }));
    const nsfw = await screen.findByRole("checkbox", { name: "Allow NSFW" });
    await expect(nsfw).toBeChecked();
    await userEvent.click(nsfw);
    await expect(nsfw).not.toBeChecked();
    await expect(screen.queryByRole("alertdialog")).toBeNull();
    await expect(api.turnSafeSearchOn).toHaveBeenCalled();
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await waitFor(() => expect(pictures(canvas)).toHaveLength(0));
    await expect(canvas.getByRole("button", { name: "Find more for Ganon" })).toBeDisabled();
    await openCard(canvas, /^Hyrule Castle/);
    await expect(canvas.getByAltText("The art picked for Hyrule Castle")).toBeVisible();
    await openCard(canvas, /^The Triforce/);
    await expect(pictures(canvas)).toHaveLength(1);
    await expect(await screen.findByText("Safe Search is on")).toBeInTheDocument();

    for (const answer of waiting) answer();
    await waitFor(() =>
      expect(canvas.getByRole("button", { name: "Search for The Triforce" })).toHaveAttribute(
        "aria-busy",
        "false",
      ),
    );
    await waitFor(() =>
      expect(screen.getAllByText("Safe Search stopped a search")).toHaveLength(2),
    );
    await expect(pictures(canvas)).toHaveLength(1);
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
    await userEvent.click(dialog.getByText("Tall"));
    await userEvent.click(dialog.getByRole("button", { name: "Save" }));
    await expect(api.editBoard).toHaveBeenCalledWith(hyrule.id, {
      title: "Hyrule again",
      theme: { ...hyrule.theme, leaveOut: "chibi", wikis: "zeldawiki.wiki", shape: "tall" },
    });
    await expect(await canvas.findByRole("heading", { name: "Hyrule again" })).toBeVisible();
    await expect(canvas.getByText("Tall art")).toBeVisible();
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
    const right = () => canvas.getByLabelText("The right name for Sol Rign");
    await userEvent.clear(right());
    await userEvent.type(right(), "Sol Ring");
    // It's still there after a look at another card.
    await openCard(canvas, /^Hyrule Castle/);
    await openCard(canvas, /^Tingle Tuner/);
    await expect(right()).toHaveValue("Sol Ring");
    await userEvent.click(canvas.getByRole("button", { name: "Correct it" }));
    await expect(api.correctBoardCard).toHaveBeenCalledWith(
      hyrule.id,
      0,
      "Sol Ring",
      defaultSettings,
    );
    await waitFor(() => expect(cards(canvas)).toHaveLength(3));
    await expect(within(cards(canvas)[1]!).getByText("Its back")).toBeVisible();
    // It can be looked for now.
    await expect(canvas.getByRole("button", { name: "Search for Tingle Tuner" })).toBeEnabled();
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
    await expect(canvas.getByText("Keeps Magic's own art")).toBeVisible();
    await expect(canvas.getByText("Picked 0")).toBeVisible();
    await expect(canvas.queryByAltText("The art picked for Hyrule Castle")).toBeNull();
    await expect(canvas.getByRole("button", { name: "Copy credits" })).toBeDisabled();
    await userEvent.click(canvas.getByRole("button", { name: "Find other art for it" }));
    await expect(api.editBoardRow).toHaveBeenCalledWith(hyrule.id, 0, { idea: "undecided" });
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

/** An artist who's still being saved isn't lost to a look at another picture meanwhile. */
export const KeepsAnArtistBeingSaved: Story = {
  beforeEach: () => {
    useThemed.setState({
      board: { ...hyrule, rows: [smallRow] },
      found: { [hyrule.id]: { 0: foundArt.slice(0, 1) } },
    });
    mocked(api.creditBoardRow).mockImplementation(async (_board, _row, artist) => {
      await new Promise((resolve) => setTimeout(resolve, 200));
      return { ...smallRow, pick: smallRow.pick && { ...smallRow.pick, artist } };
    });
  },
  play: async ({ canvas }) => {
    const artist = () => canvas.getByLabelText(/^Who made the art/);
    await userEvent.type(artist(), "Jane Doe");
    await userEvent.dblClick(canvas.getByRole("button", { name: "Next picture" }));
    await waitFor(() => expect(artist()).toHaveValue("Jane Doe"));
    await userEvent.click(artist());
    await userEvent.tab();
    await expect(api.creditBoardRow).toHaveBeenCalledTimes(1);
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

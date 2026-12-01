import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, mocked, screen, userEvent, waitFor, within } from "storybook/test";

import { abzanArmor, allDecks, eocDecks, worldShaper } from "@/__fixtures__/decks";
import { api } from "@/api";
import type { DeckSummary } from "@/bindings/DeckSummary";
import { useInput } from "@/store";

import { DECK_PAGE, DeckPicker } from "./DeckPicker";

const meta = {
  component: DeckPicker,
  decorators: [
    (Story) => (
      <div style={{ height: "640px", maxWidth: "360px", display: "flex", flexDirection: "column" }}>
        <Story />
      </div>
    ),
  ],
  beforeEach: () => {
    // Decks with a known box show a picture of it; the others, an icon.
    mocked(api.deckBox).mockImplementation(async (fileName) =>
      allDecks.decks.some((deck) => deck.fileName === fileName && deck.hasBox)
        ? `/boxes/${fileName}.png`
        : null,
    );
  },
} satisfies Meta<typeof DeckPicker>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Every deck, newest first, with its box and its set under its name. */
export const AllDecks: Story = {
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("4 decks")).toBeVisible();
    await expect(api.searchDecks).toHaveBeenCalledWith("", DECK_PAGE);
    await expect(canvas.getByText("Abzan Armor")).toBeVisible();
    await expect(canvas.getByText("Tarkir: Dragonstorm Commander")).toBeVisible();
    // A box picture shows once it has loaded.
    await waitFor(() => expect(canvas.getByAltText("The box of Abzan Armor")).toBeVisible());
    await expect(canvas.queryByAltText("The box of Arzakon's Minions")).not.toBeInTheDocument();
    await expect(canvas.queryByRole("button", { name: "Show more" })).not.toBeInTheDocument();
  },
};

/** The tops of the deck tiles, in order. */
async function tileTops(canvas: { findByRole: typeof screen.findByRole }) {
  const decks = await canvas.findByRole("radiogroup", { name: "Precon decks" });
  return within(decks)
    .getAllByRole("radio")
    .map((radio) => Math.round(radio.closest("label")?.getBoundingClientRect().top ?? 0));
}

/** One deck to a row, its box picture to the left of its name and its set. */
export const ListView: Story = {
  beforeEach: () => {
    useInput.setState({ deckView: "list" });
  },
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("4 decks")).toBeVisible();
    const box = await canvas.findByAltText("The box of Abzan Armor");
    await waitFor(() => expect(box).toBeVisible());
    const name = canvas.getByText("Abzan Armor");
    await expect(box.getBoundingClientRect().right).toBeLessThanOrEqual(
      name.getBoundingClientRect().left,
    );
    await expect(canvas.getByText("Tarkir: Dragonstorm Commander")).toBeVisible();
    const tops = await tileTops(canvas);
    await expect(new Set(tops).size).toBe(tops.length);
  },
};

/** The buttons left of the count lay the decks out, and the choice is kept. */
export const ChangeTheLayout: Story = {
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("4 decks")).toBeVisible();
    const layouts = canvas.getByRole("radiogroup", { name: "Lay out the decks" });
    // The buttons come before the count.
    await expect(layouts.getBoundingClientRect().right).toBeLessThanOrEqual(
      canvas.getByText("4 decks").getBoundingClientRect().left,
    );
    await expect(canvas.getByRole("radio", { name: "Grid" })).toBeChecked();

    await userEvent.click(canvas.getByRole("radio", { name: "List" }));
    await expect(useInput.getState().deckView).toBe("list");
    await waitFor(async () => {
      const tops = await tileTops(canvas);
      await expect(new Set(tops).size).toBe(tops.length);
    });

    await userEvent.click(canvas.getByRole("radio", { name: "Grid" }));
    await expect(useInput.getState().deckView).toBe("grid");
    await waitFor(async () => {
      // Two side by side again.
      const tops = await tileTops(canvas);
      await expect(tops[0]).toBe(tops[1]);
    });
  },
};

/** While MTGJSON's list is fetched in the list layout, placeholder rows hold
 * the decks' place: a box beside two lines. */
export const LoadingAsAList: Story = {
  beforeEach: () => {
    mocked(api.searchDecks).mockReturnValue(new Promise(() => {}));
    useInput.setState({ deckView: "list" });
  },
  play: async ({ canvas, canvasElement }) => {
    await expect(canvas.getByText("Getting the list of decks from MTGJSON…")).toBeVisible();
    const skeletons = [...canvasElement.querySelectorAll(".chakra-skeleton")];
    await expect(skeletons).toHaveLength(18);
    const [box, line] = skeletons.map((skeleton) => skeleton.getBoundingClientRect());
    await expect(box?.right ?? 0).toBeLessThanOrEqual(line?.left ?? 0);
  },
};

/** Typing a search asks the core for the decks it matches. */
export const SearchBySet: Story = {
  beforeEach: () => {
    mocked(api.searchDecks).mockImplementation(async (query) =>
      query === "set:eoc" ? eocDecks : allDecks,
    );
  },
  play: async ({ canvas }) => {
    await userEvent.type(
      canvas.getByRole("textbox", { name: "Search the precon decks" }),
      "set:eoc",
    );
    await expect(await canvas.findByText("2 decks")).toBeVisible();
    await expect(api.searchDecks).toHaveBeenLastCalledWith("set:eoc", DECK_PAGE);
    await expect(canvas.getByText("World Shaper")).toBeVisible();
    await expect(canvas.queryByText("Abzan Armor")).not.toBeInTheDocument();
    await expect(useInput.getState().deckQuery).toBe("set:eoc");
  },
};

/** The decks are one group of radio cards: clicking one picks it, and the line
 * under the list says which, and unpicks it. */
export const PickADeck: Story = {
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("radiogroup", { name: "Precon decks" })).toBeVisible();
    const tile = await canvas.findByRole("radio", { name: /Abzan Armor/ });
    await expect(tile).not.toBeChecked();
    await userEvent.click(tile);
    await expect(tile).toBeChecked();
    await expect(useInput.getState().deck).toEqual({
      fileName: abzanArmor.fileName,
      name: abzanArmor.name,
      code: abzanArmor.code,
      setName: abzanArmor.setName,
    });
    await expect(canvas.getByText("Picked")).toBeVisible();

    await userEvent.click(canvas.getByRole("button", { name: "Unpick the deck" }));
    await expect(tile).not.toBeChecked();
    await expect(useInput.getState().deck).toBeNull();
  },
};

/** Arrow keys move between decks, as in any radio group, and pick as they go. */
export const PickWithTheKeyboard: Story = {
  play: async ({ canvas }) => {
    const first = await canvas.findByRole("radio", { name: /Abzan Armor/ });
    await userEvent.click(first);
    await userEvent.keyboard("{ArrowRight}");
    await waitFor(() => expect(useInput.getState().deck?.fileName).not.toBe(abzanArmor.fileName));
    await expect(first).not.toBeChecked();
  },
};

/** Hovering a deck says what kind of deck it is. */
export const DeckType: Story = {
  play: async ({ canvas }) => {
    await userEvent.hover(await canvas.findByText("Abzan Armor"));
    await waitFor(() => expect(screen.getByRole("tooltip")).toHaveTextContent(abzanArmor.type));
  },
};

/** A deck picked before stays picked when a search hides it. */
export const PickedButHidden: Story = {
  beforeEach: () => {
    mocked(api.searchDecks).mockResolvedValue(eocDecks);
    useInput.setState({ deckQuery: "set:eoc", deck: abzanArmor });
  },
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("2 decks")).toBeVisible();
    await expect(canvas.getByText("Picked")).toBeVisible();
    // Its name may be cut short; hovering it shows it whole, with its set.
    await userEvent.hover(canvas.getByText("Abzan Armor"));
    await waitFor(() =>
      expect(screen.getByRole("tooltip")).toHaveTextContent(
        "Abzan Armor · Tarkir: Dragonstorm Commander",
      ),
    );
  },
};

/** More decks than are shown: "Show more" asks for the next lot. */
export const ShowMore: Story = {
  beforeEach: () => {
    const many: DeckSummary[] = Array.from({ length: 100 }, (_, index) => ({
      ...worldShaper,
      fileName: `Deck${index}_SLD`,
      name: `Secret Lair Drop ${index + 1}`,
      code: "SLD",
      setName: "Secret Lair Drop",
      type: "Secret Lair Drop",
      hasBox: false,
    }));
    mocked(api.searchDecks).mockImplementation(async (_query, limit) => ({
      decks: many.slice(0, limit),
      total: many.length,
    }));
  },
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("100 decks")).toBeVisible();
    await expect(canvas.queryByText(`Secret Lair Drop ${DECK_PAGE + 1}`)).not.toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Show more" }));
    // Asked a moment after the click, as after typing.
    await waitFor(() => expect(api.searchDecks).toHaveBeenLastCalledWith("", DECK_PAGE * 2));
    await expect(await canvas.findByText(`Secret Lair Drop ${DECK_PAGE + 1}`)).toBeInTheDocument();
  },
};

/** While MTGJSON's list is fetched the first time, tiles the decks' shape hold
 * their place. */
export const Loading: Story = {
  beforeEach: () => {
    mocked(api.searchDecks).mockReturnValue(new Promise(() => {}));
  },
  play: async ({ canvas, canvasElement }) => {
    await expect(canvas.getByText("Getting the list of decks from MTGJSON…")).toBeVisible();
    // Six tiles, each a box and two lines.
    await expect(canvasElement.querySelectorAll(".chakra-skeleton")).toHaveLength(18);
  },
};

/** Box pictures the core hasn't answered for yet. */
const pendingBoxes: ((path: string | null) => void)[] = [];

/** A deck's box picture arrives in a placeholder its size: the tile doesn't
 * change height when it does. */
export const BoxesLoadInPlace: Story = {
  beforeEach: () => {
    // A deck no other story has seen, so its picture isn't remembered from one.
    mocked(api.searchDecks).mockResolvedValue({
      decks: [{ ...abzanArmor, fileName: "AbzanArmor_Pending" }],
      total: 1,
    });
    pendingBoxes.length = 0;
    mocked(api.deckBox).mockImplementation(
      () => new Promise((resolve) => pendingBoxes.push(resolve)),
    );
  },
  play: async ({ canvas }) => {
    const tile = (await canvas.findByRole("radio", { name: /Abzan Armor/ })).closest("label");
    await waitFor(() => expect(pendingBoxes.length).toBeGreaterThan(0));
    const before = tile?.getBoundingClientRect().height;
    await expect(canvas.queryByAltText("The box of Abzan Armor")).not.toBeInTheDocument();

    for (const resolve of pendingBoxes) resolve("/boxes/box.png");
    await waitFor(() => expect(canvas.getByAltText("The box of Abzan Armor")).toBeVisible());
    await expect(tile?.getBoundingClientRect().height).toBe(before);
  },
};

/** A search the core can't read says why. */
export const BadSearch: Story = {
  beforeEach: () => {
    mocked(api.searchDecks).mockRejectedValue(
      "Unknown filter \u201ccolor:\u201d. Try set:, type:, name:, year: or date:",
    );
    useInput.setState({ deckQuery: "color:g" });
  },
  play: async ({ canvas }) => {
    await expect(await canvas.findByText(/Unknown filter/)).toBeVisible();
  },
};

/** A search nothing matches. */
export const NoMatches: Story = {
  beforeEach: () => {
    mocked(api.searchDecks).mockResolvedValue({ decks: [], total: 0 });
    useInput.setState({ deckQuery: "set:zzz" });
  },
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByText("No decks match")).toBeVisible());
  },
};

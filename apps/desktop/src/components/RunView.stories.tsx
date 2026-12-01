import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, mocked, screen, userEvent, waitFor } from "storybook/test";

import {
  boltFile,
  delverFile,
  finishedJobs,
  finishedSummary,
  foundBoltFile,
  karnFile,
  mixedJobs,
  skippedLines,
} from "@/__fixtures__/run";
import { defaultSettings } from "@/__fixtures__/settings";
import { api } from "@/api";
import type { KnownSource } from "@/bindings/KnownSource";
import { type JobView, useLayout, useRun } from "@/store";

import { RunView } from "./RunView";

const meta = {
  component: RunView,
  decorators: [
    (Story) => (
      <div style={{ height: "640px" }}>
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof RunView>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Before the first download. */
export const Empty: Story = {
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Nothing downloaded yet")).toBeVisible();
  },
};

/** A run has started but the Rust side hasn't planned its jobs yet: the table
 * holds placeholder rows, so nothing moves when the jobs arrive. */
export const Planning: Story = {
  beforeEach: () => {
    useRun.setState({ running: true, runId: 1 });
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Getting the list ready…")).toBeVisible();
    await expect(canvas.getByRole("progressbar")).not.toHaveAttribute("aria-valuenow");
    await expect(canvas.getByRole("table")).toHaveAttribute("aria-busy", "true");
    await expect(canvas.getAllByRole("row")).toHaveLength(6);
    await expect(canvas.getByRole("radio", { name: "All 0" })).toBeDisabled();
  },
};

/** Mid-run, with a job in every state. Failed jobs can't be retried until the run ends. */
export const Running: Story = {
  beforeEach: () => {
    useRun.setState({ running: true, runId: 1, jobs: mixedJobs, skipped: skippedLines });
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "4");
    await expect(canvas.getByText("4 of 7 cards")).toBeVisible();
    await expect(canvas.getByText(/Skipped 2 lines that aren't cards/)).toBeVisible();
    await expect(canvas.queryByRole("button", { name: /retry failed/i })).not.toBeInTheDocument();
    // Only the cards that need pointing out are marked; the rest show their art or placeholders.
    const rowOf = (text: string) => canvas.getByText(text).closest("tr");
    await expect(rowOf("Not A Real Card")).toHaveTextContent("Failed");
    await expect(canvas.getByRole("row", { name: /Delver of Secrets/ })).toHaveTextContent(
      "Partly done",
    );
    for (const label of ["Queued", "Looking up", "Done"]) {
      await expect(canvas.queryByText(label)).not.toBeInTheDocument();
    }
    // Cards still under way have no name yet: just placeholders.
    await expect(canvas.queryByText("Counterspell")).not.toBeInTheDocument();
    await expect(canvas.queryByText("Damnation")).not.toBeInTheDocument();
  },
};

/** A finished run: filters narrow the table, and failed cards can be retried. */
export const Finished: Story = {
  beforeEach: () => {
    useRun.setState({ jobs: finishedJobs, summary: finishedSummary });
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("7 of 7 cards in 12.4s")).toBeVisible();

    await userEvent.click(canvas.getByRole("radio", { name: "Failed 2" }));
    await expect(canvas.getByText("Not A Real Card")).toBeVisible();
    await expect(canvas.getByText("No art found for Insectile Aberration")).toBeVisible();
    await expect(canvas.queryByRole("row", { name: /Lightning Bolt/ })).not.toBeInTheDocument();

    await userEvent.click(canvas.getByRole("radio", { name: "MTGPics 1" }));
    // A saved card is named for its face, with its set and number below; not
    // for its file, so the artist isn't named twice.
    await expect(canvas.getByText("Karn, Scion of Urza")).toBeVisible();
    await expect(canvas.getByText("DOM 1")).toBeVisible();
    await expect(canvas.queryByText(/Chase Stone\)|\.jpg$/)).not.toBeInTheDocument();
    await expect(canvas.queryByText("Not A Real Card")).not.toBeInTheDocument();

    await userEvent.click(canvas.getByRole("button", { name: /retry failed/i }));
    await expect(api.startRun).toHaveBeenCalledWith(
      { kind: "list", text: "Delver of Secrets\nNot A Real Card" },
      defaultSettings,
      expect.any(Function),
    );
  },
};

/** Where each saved image came from, and its size in pixels, or a dash when
 * its header couldn't be read. */
export const ImageColumn: Story = {
  beforeEach: () => {
    useRun.setState({ jobs: finishedJobs, summary: finishedSummary });
  },
  play: async ({ canvas }) => {
    await expect(canvas.getAllByText("MTGPics")).toHaveLength(1);
    await expect(canvas.getAllByText("Scryfall")).toHaveLength(5);
    await expect(canvas.getByText("1920 × 1408")).toBeVisible();
    await expect(canvas.getByText("626 × 457")).toBeVisible();
    // Sol Ring, Damnation and Counterspell finish with an image of unknown size.
    await expect(canvas.getAllByText("—")).toHaveLength(3);
  },
};

/** Clicking a thumbnail shows its file in its folder, and so does Enter on it, or
 * the folder button on its row, beside its Card Anvil button; "Open folder"
 * opens the output folder. */
export const RevealFiles: Story = {
  beforeEach: () => {
    useRun.setState({ jobs: finishedJobs, summary: finishedSummary });
  },
  play: async ({ canvas }) => {
    const thumbnail = canvas.getByRole("button", {
      name: "Show Karn, Scion of Urza's art in its folder",
    });
    await userEvent.click(thumbnail);
    await expect(api.revealFile).toHaveBeenCalledWith(karnFile.path);

    mocked(api.revealFile).mockClear();
    thumbnail.focus();
    await userEvent.keyboard("{Enter}");
    await expect(api.revealFile).toHaveBeenCalledWith(karnFile.path);

    mocked(api.revealFile).mockClear();
    const reveal = canvas.getByRole("button", {
      name: "Show Karn, Scion of Urza (DOM) 1 in its folder",
    });
    await expect(reveal.nextElementSibling).toHaveAccessibleName(
      "Send Karn, Scion of Urza (DOM) 1 to Card Anvil",
    );
    await userEvent.click(reveal);
    await expect(api.revealFile).toHaveBeenCalledWith(karnFile.path);

    await userEvent.click(canvas.getByRole("button", { name: /open folder/i }));
    await expect(api.openFolder).toHaveBeenCalledWith(defaultSettings.outputDir);
  },
};

/** A list saved in its own folder: "Open folder" opens that folder, and a retry saves there too. */
export const ListFolder: Story = {
  beforeEach: () => {
    useRun.setState({
      jobs: finishedJobs,
      summary: finishedSummary,
      folder: `${defaultSettings.outputDir}/Burn deck`,
      listFolder: "Burn deck",
    });
  },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: /open folder/i }));
    await expect(api.openFolder).toHaveBeenCalledWith(`${defaultSettings.outputDir}/Burn deck`);

    await userEvent.click(canvas.getByRole("button", { name: /retry failed/i }));
    await expect(api.startRun).toHaveBeenCalledWith(
      { kind: "list", text: "Delver of Secrets\nNot A Real Card", folder: "Burn deck" },
      defaultSettings,
      expect.any(Function),
    );
  },
};

/** A Tauri command that fails shows its error as a toast. */
export const OpenFolderFails: Story = {
  beforeEach: () => {
    useRun.setState({ jobs: finishedJobs, summary: finishedSummary });
    mocked(api.openFolder).mockRejectedValue("No such folder");
  },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: /open folder/i }));
    // Toasts render in a portal, outside the canvas.
    await waitFor(() => expect(screen.getByText("Couldn't open the folder")).toBeVisible());
    await expect(screen.getByText("No such folder")).toBeInTheDocument();
  },
};

/** The run couldn't start, so there are no jobs to show. */
export const StartFailed: Story = {
  beforeEach: () => {
    useRun.setState({ error: "EDHREC no longer has the list “Top 100, past month”" });
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("The download couldn't start")).toBeVisible();
  },
};

/** A cancelled run says so instead of "Finished". */
export const Cancelled: Story = {
  beforeEach: () => {
    useRun.setState({
      jobs: mixedJobs.map((job) =>
        job.status.state === "done" ? job : { ...job, status: { state: "cancelled" } },
      ),
      summary: { ...finishedSummary, done: 3, partial: 0, failed: 0, cancelled: 4 },
    });
  },
  play: async ({ canvas }) => {
    await expect(canvas.queryByText("Finished")).not.toBeInTheDocument();
    // The progress label plus one mark per cancelled job.
    await expect(canvas.getAllByText("Cancelled")).toHaveLength(5);
  },
};

/** A saved image has a button for each place to look for a larger copy:
 * Google Lens, and the artist on ArtStation, DeviantArt and Pixiv. */
export const FindLargerCopy: Story = {
  beforeEach: () => {
    useRun.setState({ runId: 3, jobs: finishedJobs, summary: finishedSummary });
  },
  play: async ({ canvas }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Search Google Lens for this art, for Lightning Bolt" }),
    );
    await expect(api.findLargerCopy).toHaveBeenLastCalledWith(
      3,
      2,
      0,
      "lens",
      expect.any(Function),
    );
    await userEvent.click(
      canvas.getByRole("button", {
        name: "Look for Christopher Moeller on ArtStation, for Lightning Bolt",
      }),
    );
    await expect(api.findLargerCopy).toHaveBeenLastCalledWith(
      3,
      2,
      0,
      "artstation",
      expect.any(Function),
    );
    await expect(
      canvas.getByRole("button", { name: /Look for Christopher Moeller on DeviantArt/ }),
    ).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: /Look for Christopher Moeller on Pixiv/ }),
    ).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: /Look for Christopher Moeller on Instagram/ }),
    ).toBeVisible();
    await userEvent.click(
      canvas.getByRole("button", {
        name: "Open Christopher Moeller's website, for Lightning Bolt",
      }),
    );
    await expect(api.findLargerCopy).toHaveBeenLastCalledWith(
      3,
      2,
      0,
      "website",
      expect.any(Function),
    );
  },
};

/** MTGPics' art has the search buttons too. */
export const FindLargerCopyOfMtgpicsArt: Story = {
  beforeEach: () => {
    useRun.setState({ runId: 3, jobs: finishedJobs, summary: finishedSummary });
  },
  play: async ({ canvas }) => {
    await userEvent.click(
      canvas.getByRole("button", {
        name: "Look for Chase Stone on ArtStation, for Karn, Scion of Urza",
      }),
    );
    await expect(api.findLargerCopy).toHaveBeenLastCalledWith(
      3,
      1,
      0,
      "artstation",
      expect.any(Function),
    );
  },
};

/** The run says which artists MTGPics links a website for: the button opens
 * one it does, and is off for one it doesn't. */
export const ArtistWebsites: Story = {
  beforeEach: () => {
    useRun.setState({
      runId: 3,
      jobs: finishedJobs,
      summary: finishedSummary,
      websites: { "Chase Stone": "https://www.chasestone.com", "Christopher Moeller": null },
    });
  },
  play: async ({ canvas }) => {
    const none = canvas.getByRole("button", {
      name: "MTGPics lists no website for Christopher Moeller, for Lightning Bolt",
    });
    await expect(none).toBeDisabled();
    // Its tooltip still says why.
    if (none.parentElement) await userEvent.hover(none.parentElement);
    await waitFor(() =>
      expect(screen.getByText("MTGPics lists no website for Christopher Moeller")).toBeVisible(),
    );

    await userEvent.click(
      canvas.getByRole("button", {
        name: "Open Chase Stone's website (chasestone.com), for Karn, Scion of Urza",
      }),
    );
    await expect(api.findLargerCopy).toHaveBeenLastCalledWith(
      3,
      1,
      0,
      "website",
      expect.any(Function),
    );
  },
};

/** An image the user saves in the Lens window takes the place of Scryfall's in its row. */
export const SavesAFoundCopy: Story = {
  beforeEach: () => {
    useRun.setState({ runId: 3, jobs: finishedJobs, summary: finishedSummary });
    mocked(api.findLargerCopy).mockImplementation(async (run, job, _face, _site, onEvent) => {
      onEvent({ event: "saved", run, job, file: foundBoltFile, replaced: boltFile.path });
    });
  },
  play: async ({ canvas }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Search Google Lens for this art, for Lightning Bolt" }),
    );
    await waitFor(() =>
      expect(screen.getByText("Saved the larger copy of Lightning Bolt")).toBeVisible(),
    );
    await expect(canvas.getByText("2400 × 1752")).toBeVisible();
    await userEvent.click(canvas.getByRole("radio", { name: "Found 1" }));
    await expect(canvas.getByRole("button", { name: /^Found · 2400 × 1752/ })).toBeVisible();
  },
};

/** Asked to find the art on a page, the app found no image there large enough. */
export const NothingOnThePage: Story = {
  beforeEach: () => {
    useRun.setState({ runId: 3, jobs: finishedJobs, summary: finishedSummary });
    mocked(api.findLargerCopy).mockImplementation(async (_run, _job, _face, _site, onEvent) => {
      onEvent({ event: "noImages", face: "Lightning Bolt" });
    });
  },
  play: async ({ canvas }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Search Google Lens for this art, for Lightning Bolt" }),
    );
    await waitFor(() =>
      expect(screen.getByText("No image on this page is large enough")).toBeVisible(),
    );
    await expect(
      screen.getByText("None could be a larger copy of Lightning Bolt's art."),
    ).toBeVisible();
  },
};

/** Asked to find the art on a page, the app has its images to choose from. */
export const ImagesOnThePage: Story = {
  beforeEach: () => {
    useRun.setState({ runId: 3, jobs: finishedJobs, summary: finishedSummary });
    mocked(api.findLargerCopy).mockImplementation(async (_run, _job, _face, _site, onEvent) => {
      onEvent({ event: "checking", face: "Lightning Bolt", page: true });
      onEvent({
        event: "choose",
        token: 9,
        face: "Lightning Bolt",
        images: [
          {
            path: "C:/cache/page-1.jpg",
            size: { width: 2400, height: 1752 },
            doubt: null,
            host: "cdna.artstation.com",
          },
        ],
      });
    });
  },
  play: async ({ canvas }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Search Google Lens for this art, for Lightning Bolt" }),
    );
    await waitFor(() => expect(useRun.getState().pageImages?.token).toBe(9));
    // The dialog takes over from the spinner.
    await waitFor(() =>
      expect(screen.queryByText("Downloading the images on the page…")).not.toBeInTheDocument(),
    );
  },
};

/** Found art is named as such, links to the page it came from, and can be
 * looked for again, as any image can. */
export const FoundArt: Story = {
  beforeEach: () => {
    useRun.setState({
      runId: 3,
      jobs: finishedJobs.map((job) =>
        job.id === 2
          ? { ...job, status: { state: "done", files: [foundBoltFile], missing: [] } }
          : job,
      ),
      summary: finishedSummary,
    });
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Found")).toBeVisible();

    await userEvent.click(
      canvas.getByRole("button", { name: "Open the page Lightning Bolt's art came from" }),
    );
    await expect(api.openFoundPage).toHaveBeenCalledWith(3, 2, 0);

    await userEvent.click(
      canvas.getByRole("button", { name: "Search Google Lens for this art, for Lightning Bolt" }),
    );
    await expect(api.findLargerCopy).toHaveBeenLastCalledWith(
      3,
      2,
      0,
      "lens",
      expect.any(Function),
    );
  },
};

/** Where Lightning Bolt's art is known to be, the found copy saved now. */
const boltSources: KnownSource[] = [
  {
    source: "mtgpics",
    copy: null,
    site: null,
    host: null,
    size: { width: 1600, height: 1168 },
    current: false,
  },
  {
    source: "scryfall",
    copy: null,
    site: null,
    host: null,
    size: { width: 626, height: 457 },
    current: false,
  },
  {
    source: "web",
    copy: 7,
    site: "lens",
    host: "artstation.com",
    size: { width: 2400, height: 1752 },
    current: true,
  },
  {
    source: "web",
    copy: 8,
    site: "instagram",
    host: "instagram.com",
    size: { width: 1440, height: 1051 },
    current: false,
  },
];

/** A found copy replaced the art by mistake: its source button offers the other
 * places its art is known to be, and saves it from one. */
export const SaveArtFromAnotherSource: Story = {
  beforeEach: () => {
    useRun.setState({
      runId: 3,
      jobs: finishedJobs.map((job) =>
        job.id === 2
          ? { ...job, status: { state: "done", files: [foundBoltFile], missing: [] } }
          : job,
      ),
      summary: finishedSummary,
    });
    mocked(api.artSources).mockResolvedValue(boltSources);
    mocked(api.saveArtFrom).mockResolvedValue({
      ...boltFile,
      path: boltFile.path.replace("Scryfall", "MTGPics"),
      source: "mtgpics",
      size: { width: 1600, height: 1168 },
    });
  },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: /^Found · 2400 × 1752/ }));
    await expect(api.artSources).toHaveBeenCalledWith(3, 2, 0);
    // Each with its size.
    const mtgpics = await screen.findByRole("menuitem", { name: "MTGPics · 1600 × 1168" });
    await waitFor(() => expect(mtgpics).toBeVisible());
    await waitFor(() =>
      expect(screen.getByRole("menuitem", { name: "Scryfall · 626 × 457" })).toBeVisible(),
    );
    // Each found copy, with its site, size and where it was found from; the
    // one saved now can't be chosen again.
    await expect(
      screen.getByRole("menuitem", { name: /artstation\.com · 2400 × 1752 \(saved now\)/ }),
    ).toHaveAttribute("aria-disabled", "true");
    const instagram = screen.getByRole("menuitem", { name: /instagram\.com · 1440 × 1051/ });
    await expect(instagram).toHaveTextContent("Found from Instagram");
    await expect(instagram).not.toHaveAttribute("aria-disabled");

    await userEvent.click(mtgpics);
    await expect(api.saveArtFrom).toHaveBeenCalledWith(3, 2, 0, "mtgpics", null);
    await waitFor(() =>
      expect(screen.getByText("Saved Lightning Bolt's art from MTGPics")).toBeVisible(),
    );
    await expect(canvas.getByRole("button", { name: /^MTGPics · 1600 × 1168/ })).toBeVisible();
    await expect(canvas.queryByText("Found")).not.toBeInTheDocument();
  },
};

/** A two-faced card has a source button for each face, and names each face by
 * its artist. */
export const SourcesForEachFace: Story = {
  beforeEach: () => {
    const front = { ...boltFile, face: "Delver of Secrets", artist: "Matt Stewart" };
    const back = {
      ...front,
      face: "Insectile Aberration",
      faceIndex: 1,
      path: `${boltFile.path}-back`,
    };
    useRun.setState({
      runId: 3,
      jobs: [
        {
          id: 1,
          label: "Delver of Secrets",
          line: "Delver of Secrets",
          images: 2,
          status: { state: "done", files: [front, back], missing: [] },
        },
      ],
      summary: finishedSummary,
    });
    mocked(api.artSources).mockResolvedValue([
      { source: "scryfall", copy: null, site: null, host: null, size: null, current: true },
    ]);
  },
  play: async ({ canvas, canvasElement }) => {
    // Each face has its own thumbnail, on a line as tall as it.
    await expect(canvasElement.querySelectorAll("img")).toHaveLength(2);
    // Each face is named in the Card column, so its artist line names only the artist.
    await expect(canvas.getByText("Delver of Secrets", { selector: "p" })).toBeVisible();
    await expect(canvas.getByText("Insectile Aberration", { selector: "p" })).toBeVisible();
    const artists = canvas.getAllByText("Matt Stewart", { selector: "p" });
    await expect(artists).toHaveLength(2);
    await expect(canvas.queryByText(/· Matt Stewart/)).not.toBeInTheDocument();
    const back = artists[1];
    if (!back) throw new Error("No artist line for the back face");
    await expect(back).toBeVisible();
    // A line per face, as tall as its thumbnail.
    await expect(back.parentElement?.parentElement?.getBoundingClientRect().height).toBe(48);

    for (const [face, index] of [
      ["Delver of Secrets", 0],
      ["Insectile Aberration", 1],
    ] as const) {
      await userEvent.click(
        canvas.getByRole("button", { name: new RegExp(`choose where ${face}'s art`) }),
      );
      await expect(api.artSources).toHaveBeenCalledWith(3, 1, index);
      const group = await screen.findByText("Use the art from");
      await waitFor(() => expect(group).toBeVisible());
      await userEvent.keyboard("{Escape}");
      await waitFor(() => expect(screen.queryByRole("menu")).not.toBeInTheDocument());
    }
  },
};

/** The search can't open: the error shows as a toast. */
export const FindLargerCopyFails: Story = {
  beforeEach: () => {
    useRun.setState({ runId: 3, jobs: finishedJobs, summary: finishedSummary });
    mocked(api.findLargerCopy).mockRejectedValue("Scryfall has no art crop of Lightning Bolt");
  },
  play: async ({ canvas }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Search Google Lens for this art, for Lightning Bolt" }),
    );
    await waitFor(() => expect(screen.getByText("Couldn't open the search")).toBeVisible());
  },
};

/** Karn before its art is saved. */
const karnJob: JobView = {
  id: 1,
  label: "Karn, Scion of Urza (DOM) 1",
  line: "",
  images: 1,
  status: { state: "queued" },
};

/** Delver of Secrets, with its two faces, as its art is being saved. */
const delverJob: JobView = {
  id: 2,
  label: "Delver of Secrets (ISD) 51",
  line: "",
  images: 2,
  status: { state: "downloading", images: 2 },
};

/** How many lines of text an element takes up. */
function lineCount(element: HTMLElement): number {
  return Math.round(element.offsetHeight / parseFloat(getComputedStyle(element).lineHeight));
}

/** Whether an element's content fits it, nothing cut short or spilling out. */
function fits(element: HTMLElement): boolean {
  return element.scrollWidth <= element.clientWidth;
}

/** Whether every saved image's source button is whole and inside its cell. */
function sourceButtonsWhole(canvas: { getAllByRole: typeof screen.getAllByRole }): boolean {
  const buttons = canvas.getAllByRole("button", { name: /: choose where .*'s art comes from$/ });
  return buttons.every((button) => {
    const cell = button.closest("td");
    return (
      fits(button) &&
      cell !== null &&
      button.getBoundingClientRect().right <= cell.getBoundingClientRect().right
    );
  });
}

/** Every saved image's source button, and the artist on a line below it, fit
 * uncut beside the buttons that follow. */
export const ImageLines: Story = {
  decorators: [
    (Story) => (
      <div style={{ width: "1200px" }}>
        <Story />
      </div>
    ),
  ],
  beforeEach: () => {
    useRun.setState({ jobs: finishedJobs, summary: finishedSummary });
  },
  play: async ({ canvas }) => {
    const buttons = canvas.getAllByRole("button", { name: /: choose where .*'s art comes from$/ });
    await expect(buttons.length).toBeGreaterThan(1);
    for (const button of buttons) {
      await waitFor(() => expect(fits(button)).toBe(true));
    }
    const artist = canvas.getByText("Christopher Moeller", { selector: "p" });
    await expect(fits(artist)).toBe(true);
    await expect(lineCount(artist)).toBe(1);

    // A card's name on one line, whole, and its set and number on one below.
    const name = canvas.getByText("Lightning Bolt", { selector: "p" });
    await expect(lineCount(name)).toBe(1);
    await expect(fits(name)).toBe(true);
    const printing = canvas.getByText("M10 146");
    await expect(lineCount(printing)).toBe(1);
    await expect(fits(printing)).toBe(true);

    // Image takes the room Card doesn't need: its cells reach the row's end,
    // and its buttons are on one line, at the end of the cell.
    const table = canvas.getByRole("table");
    await waitFor(() => expect(table.dataset.searches).toBe("inline"));
    const row = name.closest("tr");
    const cell = row?.querySelector("td:last-child");
    await expect(cell?.getBoundingClientRect().right).toBeCloseTo(
      row?.getBoundingClientRect().right ?? 0,
      0,
    );
    const website = canvas.getByRole("button", { name: /website.*, for Lightning Bolt$/ });
    // Its cell's padding is the room kept for the scrollbar (10px).
    await expect(website.getBoundingClientRect().right).toBeCloseTo(
      (cell?.getBoundingClientRect().right ?? 0) - 10,
      0,
    );
  },
};

/** Whether every image line's buttons end inside its cell's padding, clear of
 * the scrollbar, whether they're on one line or in a menu. */
function imageLinesFit(table: HTMLElement): boolean {
  return [...table.querySelectorAll("[data-source-button]")].every((source) => {
    const line = source.parentElement;
    const cell = source.closest("td");
    if (!line || !cell) return false;
    const right = Math.max(
      ...[...line.querySelectorAll("button")]
        .map((button) => button.getBoundingClientRect())
        .filter((box) => box.width > 0)
        .map((box) => box.right),
    );
    return right <= cell.getBoundingClientRect().right - 10 + 0.5;
  });
}

/** Art found on the web, with a wide source label and a page button, as the
 * window narrows: the Image column puts its buttons on one line while it has
 * room for the widest line's, and folds them into a menu once it hasn't, so no
 * line's buttons ever run past its cell or under the scrollbar. */
export const WideSourceLabel: Story = {
  decorators: [
    (Story) => (
      <div data-testid="panel" style={{ width: "1000px" }}>
        <Story />
      </div>
    ),
  ],
  beforeEach: () => {
    useRun.setState({
      runId: 1,
      jobs: [
        ...finishedJobs,
        {
          ...karnJob,
          id: 99,
          images: 1,
          status: {
            state: "done",
            files: [{ ...foundBoltFile, size: { width: 4000, height: 5600 } }],
            missing: [],
          },
        },
      ],
    });
  },
  play: async ({ canvas }) => {
    const table = canvas.getByRole("table");
    // The decorator's frame, which stands in for the run panel.
    const frame = canvas.getByTestId("panel");

    await waitFor(() => expect(table.dataset.searches).toBe("inline"));
    for (let width = 1000; width >= 600; width -= 10) {
      frame.style.width = `${width}px`;
      await waitFor(() => expect(imageLinesFit(table)).toBe(true));
    }
    await expect(table.dataset.searches).toBe("menu");
  },
};

/** A card with the longest name there is, as a list names it. */
const LONG_LABEL = "Avacyn's Collar, the Symbol of Her Church (SLD) 1234";

/** Its face's name, longer than the Card column shows whole. */
const LONG_FACE = "Avacyn's Collar, the Symbol of Her Church";

/** Its saved art: a long card name by a short artist credit. */
const longFaceFile = {
  ...boltFile,
  path: boltFile.path.replace(/[^/]+$/, `${LONG_FACE} (Christopher Moeller) [SLD] {1234}.jpg`),
  face: LONG_FACE,
  set: "SLD",
  number: "1234",
};

/** The longest name the Card column shows whole. */
const CAP_FACE = "Okina, Temple to the Grandfathers";

/** Its saved art. */
const capFaceFile = {
  ...boltFile,
  path: boltFile.path.replace(/[^/]+$/, `${CAP_FACE} (Toshiaki Takayama) [CHK] {280}.jpg`),
  face: CAP_FACE,
  set: "CHK",
  number: "280",
  artist: "Toshiaki Takayama",
};

/** A short card name by an artist credit as long. */
const longArtistFile = {
  ...boltFile,
  path: boltFile.path.replace(".jpg", " (2).jpg"),
  artist: "Christopher Moeller & Rebecca Guay-Mitchell",
};

/** The jobs the long-name stories show. */
function longNameJobs(): JobView[] {
  return [
    {
      ...karnJob,
      label: LONG_LABEL,
      status: { state: "done", files: [longFaceFile], missing: [] },
    },
    { ...delverJob, status: { state: "done", files: [longArtistFile], missing: [] } },
    {
      ...karnJob,
      id: 3,
      label: "Okina, Temple to the Grandfathers (CHK) 280",
      status: { state: "done", files: [capFaceFile], missing: [] },
    },
  ];
}

/** Whether the Card column shows Okina's name whole, and cuts the longest name
 * short, each on one line beside its row's buttons. */
function namesCapped(canvas: { getByText: typeof screen.getByText }): boolean {
  const cap = canvas.getByText(CAP_FACE, { selector: "p" });
  const long = canvas.getByText(LONG_FACE, { selector: "p" });
  return lineCount(cap) === 1 && fits(cap) && lineCount(long) === 1 && !fits(long);
}

/** The longest card name there is, and an artist credit as long, in a panel
 * only just wide enough for them: the Card column is as wide as Okina's name
 * needs, so it shows whole and the longer one is cut short, each on one line
 * beside its row's buttons; the source buttons are whole, and the table fits
 * the panel, never scrolling sideways. The buttons that look for a larger copy
 * fold into a menu. */
export const LongNames: Story = {
  decorators: [
    (Story) => (
      <div style={{ width: "760px" }}>
        <Story />
      </div>
    ),
  ],
  beforeEach: () => {
    useRun.setState({ runId: 1, jobs: longNameJobs() });
  },
  play: async ({ canvas }) => {
    await waitFor(() => expect(namesCapped(canvas)).toBe(true));
    await waitFor(() => expect(sourceButtonsWhole(canvas)).toBe(true));
    await expect(canvas.getByText("SLD 1234")).toBeVisible();

    // The panel asks for no more room than it has, and the table fits it.
    await expect(useLayout.getState().runPanelMin).toBeLessThanOrEqual(760);
    const viewport = canvas.getByRole("table").closest<HTMLElement>("[data-part=viewport]");
    await expect(viewport && fits(viewport)).toBe(true);

    // A button for each site would outrun the Image column, so they're a menu.
    await expect(
      canvas.queryByRole("button", { name: /Search Google Lens for this art/ }),
    ).not.toBeInTheDocument();
    await userEvent.click(
      canvas.getByRole("button", { name: "Look for a larger copy of Lightning Bolt's art" }),
    );
    const lens = await screen.findByRole("menuitem", { name: "Search Google Lens for this art" });
    await waitFor(() => expect(lens).toBeVisible());
    await userEvent.click(lens);
    await expect(api.findLargerCopy).toHaveBeenCalledWith(1, 2, 0, "lens", expect.any(Function));
  },
};

/** The same names in a panel too narrow for them: neither column gives way, so
 * only the name longer than Okina's is cut short, as in a wide panel, and the
 * source buttons are whole. The panel asks for the room it needs, which `App` keeps
 * the window at least as wide as; until it is, the table scrolls sideways inside
 * its panel, and nothing spills out of the panel. */
export const NarrowPanel: Story = {
  decorators: [
    (Story) => (
      <div data-testid="panel" style={{ width: "500px" }}>
        <Story />
      </div>
    ),
  ],
  beforeEach: () => {
    useRun.setState({ runId: 1, jobs: longNameJobs() });
  },
  play: async ({ canvas }) => {
    await waitFor(() => expect(namesCapped(canvas)).toBe(true));
    await waitFor(() => expect(sourceButtonsWhole(canvas)).toBe(true));
    await expect(useLayout.getState().runPanelMin).toBeGreaterThan(500);

    // At its narrowest, the Image column keeps no room for a page button these
    // images don't have: the search button sits just after the source button,
    // two gaps (0.5rem) along, as the first site button does in a wider one.
    for (const face of ["Avacyn's Collar, the Symbol of Her Church", "Lightning Bolt"]) {
      const source = canvas.getByRole("button", {
        name: new RegExp(`: choose where ${face}'s art comes from$`),
      });
      const search = canvas.getByRole("button", {
        name: `Look for a larger copy of ${face}'s art`,
      });
      const cell = search.closest("td");
      // Once the Image column has followed the source buttons as their font loaded.
      await waitFor(() => {
        const between = search.getBoundingClientRect().left - source.getBoundingClientRect().right;
        expect(between).toBeGreaterThanOrEqual(7);
        expect(between).toBeLessThanOrEqual(10);
        // And it keeps clear of the scrollbar, inside its cell's padding, as in a wider one.
        const room = cell
          ? cell.getBoundingClientRect().right - search.getBoundingClientRect().right
          : 0;
        expect(room).toBeGreaterThanOrEqual(9.5);
      });
    }

    // The table scrolls, not the page.
    const viewport = canvas.getByRole("table").closest<HTMLElement>("[data-part=viewport]");
    await expect(viewport && fits(viewport)).toBe(false);
    // The decorator's frame, which stands in for the run panel.
    await expect(fits(canvas.getByTestId("panel"))).toBe(true);
  },
};

/** A row is as tall as it will be once its art is saved: a line per image the
 * job says it will save, held by placeholders until each arrives. */
export const RowsKeepTheirHeight: Story = {
  beforeEach: () => {
    useRun.setState({ running: true, runId: 1, jobs: [karnJob, delverJob] });
  },
  play: async ({ canvas }) => {
    // Karn's row and Delver's; neither is named until it's saved.
    const heights = () =>
      canvas.getAllByRole("row").map((row) => row.getBoundingClientRect().height);
    const before = heights();
    // Two faces make a row taller than one.
    await expect(before[1]).toBeGreaterThan(before[0] ?? 0);

    // Karn is saved, and Delver's back is missing.
    useRun.setState({
      jobs: [
        { ...karnJob, status: { state: "done", files: [karnFile], missing: [] } },
        {
          ...delverJob,
          status: { state: "done", files: [delverFile], missing: ["Insectile Aberration"] },
        },
      ],
    });
    await waitFor(() =>
      expect(canvas.getByText("No art found for Insectile Aberration")).toBeVisible(),
    );
    await expect(heights()).toEqual(before);
  },
};

/** The button that sends the run's art to Card Anvil. */
const sendButton = (canvas: { getByRole: typeof screen.getByRole }) =>
  canvas.getByRole("button", { name: "Send to Card Anvil" });

/** "Send to Card Anvil" hands the run's art over, and waits while Card Anvil takes it. */
export const SendToCardAnvil: Story = {
  beforeEach: () => {
    useRun.setState({ runId: 3, jobs: finishedJobs, summary: finishedSummary });
  },
  play: async ({ canvas }) => {
    let deliver: (() => void) | undefined;
    mocked(api.sendToCardAnvil).mockReturnValue(
      new Promise((resolve) => {
        deliver = () => resolve({ outcome: "delivered", images: 6 });
      }),
    );
    await userEvent.click(sendButton(canvas));
    await expect(api.sendToCardAnvil).toHaveBeenCalledWith(3, null, defaultSettings);
    // One send at a time.
    await waitFor(() => expect(screen.getByText("Sending the art to Card Anvil…")).toBeVisible());
    await expect(sendButton(canvas)).toBeDisabled();

    deliver?.();
    await waitFor(() => expect(screen.getByText("Sent 6 images to Card Anvil")).toBeVisible());
    await expect(screen.getByText("Card Anvil will ask where to put them.")).toBeVisible();
    await waitFor(() => expect(sendButton(canvas)).toBeEnabled());
  },
};

/** Card Anvil isn't installed: the toast says so, and offers its download page. */
export const CardAnvilNotFound: Story = {
  beforeEach: () => {
    useRun.setState({ runId: 3, jobs: finishedJobs, summary: finishedSummary });
    mocked(api.sendToCardAnvil).mockResolvedValue({ outcome: "notFound" });
  },
  play: async ({ canvas }) => {
    await userEvent.click(sendButton(canvas));
    await waitFor(() => expect(screen.getByText("Card Anvil isn't installed")).toBeVisible());
    await expect(screen.getByText("Install it, or choose where it is in Settings.")).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Get Card Anvil" }));
    await expect(api.openCardAnvilSite).toHaveBeenCalled();
  },
};

/** Card Anvil started but hasn't taken the art yet: it may still be starting, or be too old
 * to know how. */
export const CardAnvilNotYetTaken: Story = {
  beforeEach: () => {
    useRun.setState({ runId: 3, jobs: finishedJobs, summary: finishedSummary });
    mocked(api.sendToCardAnvil).mockResolvedValue({
      outcome: "notYetTaken",
      images: 6,
      request: "18c3f7a9e2b-1f4",
    });
  },
  play: async ({ canvas }) => {
    await userEvent.click(sendButton(canvas));
    await waitFor(() =>
      expect(screen.getByText("Card Anvil hasn't taken the art yet")).toBeVisible(),
    );
    await expect(
      screen.getByText(
        "It may still be starting, so give it a minute before sending again. If it doesn't ask where to put them by then, update Card Anvil.",
      ),
    ).toBeVisible();
    await expect(screen.getByRole("button", { name: "Get Card Anvil" })).toBeVisible();
    // It's still watched for.
    await expect(api.cardAnvilTaken).toHaveBeenCalledWith("18c3f7a9e2b-1f4");
    await waitFor(() => expect(sendButton(canvas)).toBeEnabled());
  },
};

/** Card Anvil was slow to start, and took the art after the send stopped waiting: the
 * toast turns into the one for a send it took. */
export const CardAnvilTakesItLate: Story = {
  beforeEach: () => {
    useRun.setState({ runId: 3, jobs: finishedJobs, summary: finishedSummary });
    mocked(api.sendToCardAnvil).mockResolvedValue({
      outcome: "notYetTaken",
      images: 6,
      request: "18c3f7a9e2b-1f4",
    });
  },
  play: async ({ canvas }) => {
    let take: (() => void) | undefined;
    mocked(api.cardAnvilTaken).mockReturnValue(
      new Promise((resolve) => {
        take = () => resolve(true);
      }),
    );
    await userEvent.click(sendButton(canvas));
    await waitFor(() =>
      expect(screen.getByText("Card Anvil hasn't taken the art yet")).toBeVisible(),
    );

    take?.();
    await waitFor(() => expect(screen.getByText("Sent 6 images to Card Anvil")).toBeVisible());
    await expect(screen.queryByText("Card Anvil hasn't taken the art yet")).toBeNull();
  },
};

/** More cards than Card Anvil takes at once: the toast says to send a few at a time. */
export const TooManyForCardAnvil: Story = {
  beforeEach: () => {
    useRun.setState({ runId: 3, jobs: finishedJobs, summary: finishedSummary });
    mocked(api.sendToCardAnvil).mockResolvedValue({ outcome: "tooMany", cards: 1204, max: 1000 });
  },
  play: async ({ canvas }) => {
    await userEvent.click(sendButton(canvas));
    await waitFor(() => expect(screen.getByText("Too many cards for Card Anvil")).toBeVisible());
    await expect(
      screen.getByText(/up to 1,000 cards at a time, and that's 1,204 cards/),
    ).toBeVisible();
    await expect(screen.getByText(/the Card Anvil button on each card's row/)).toBeVisible();
  },
};

/** Card Anvil couldn't be started: the error shows as a toast. */
export const SendToCardAnvilFails: Story = {
  beforeEach: () => {
    useRun.setState({ runId: 3, jobs: finishedJobs, summary: finishedSummary });
    mocked(api.sendToCardAnvil).mockRejectedValue("Couldn't start Card Anvil: access denied");
  },
  play: async ({ canvas }) => {
    await userEvent.click(sendButton(canvas));
    await waitFor(() =>
      expect(screen.getByText("Couldn't send the art to Card Anvil")).toBeVisible(),
    );
    await expect(screen.getByText("Couldn't start Card Anvil: access denied")).toBeVisible();
    await waitFor(() => expect(sendButton(canvas)).toBeEnabled());
  },
};

/** A row's Card Anvil button sends that card's art alone, and waits while it's taken. A row
 * with no art has none. */
export const SendARowToCardAnvil: Story = {
  beforeEach: () => {
    useRun.setState({ runId: 3, jobs: finishedJobs, summary: finishedSummary });
  },
  play: async ({ canvas }) => {
    await expect(
      canvas.queryByRole("button", { name: "Send Not A Real Card to Card Anvil" }),
    ).not.toBeInTheDocument();

    let deliver: (() => void) | undefined;
    mocked(api.sendToCardAnvil).mockReturnValue(
      new Promise((resolve) => {
        deliver = () => resolve({ outcome: "delivered", images: 1 });
      }),
    );
    const send = canvas.getByRole("button", { name: "Send Lightning Bolt to Card Anvil" });
    await userEvent.click(send);
    await expect(api.sendToCardAnvil).toHaveBeenCalledWith(3, [2], defaultSettings);
    await expect(send).toBeDisabled();

    deliver?.();
    await waitFor(() => expect(screen.getByText("Sent 1 image to Card Anvil")).toBeVisible());
    await expect(screen.getByText("Card Anvil will ask where to put it.")).toBeVisible();
    await waitFor(() => expect(send).toBeEnabled());
  },
};

/** Nothing is sent while the run is still going, or before it has saved any art. */
export const SendToCardAnvilAfterTheRun: Story = {
  beforeEach: () => {
    useRun.setState({ running: true, runId: 1, jobs: mixedJobs });
  },
  play: async ({ canvas }) => {
    await expect(sendButton(canvas)).toBeDisabled();

    useRun.setState({
      running: false,
      jobs: mixedJobs.map((job) => ({ ...job, status: { state: "cancelled" } })),
    });
    await waitFor(() => expect(canvas.getAllByText("Cancelled").length).toBeGreaterThan(1));
    await expect(sendButton(canvas)).toBeDisabled();
  },
};

import {
  Box,
  Button,
  Center,
  Flex,
  HStack,
  IconButton,
  Image,
  Spacer,
  Spinner,
  Stack,
  Table,
  Text,
  VisuallyHidden,
} from "@chakra-ui/react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { IconType } from "react-icons";
import {
  LuAnvil,
  LuBan,
  LuCheck,
  LuChevronDown,
  LuCircleX,
  LuClipboardCopy,
  LuExternalLink,
  LuFolderOpen,
  LuGlobe,
  LuImageDown,
  LuImageOff,
  LuRotateCcw,
  LuSearch,
  LuTriangleAlert,
} from "react-icons/lu";
import { SiArtstation, SiDeviantart, SiGooglelens, SiInstagram, SiPixiv } from "react-icons/si";

import { api } from "@/api";
import type { ArtSource } from "@/bindings/ArtSource";
import type { JobStatus } from "@/bindings/JobStatus";
import type { KnownSource } from "@/bindings/KnownSource";
import type { SavedFile } from "@/bindings/SavedFile";
import type { Site } from "@/bindings/Site";
import { Alert } from "@mtg-art/ui/alert";
import { EmptyState } from "@mtg-art/ui/empty-state";
import { MenuContent, MenuItem, MenuItemGroup, MenuRoot, MenuTrigger } from "@mtg-art/ui/menu";
import { ProgressBar, ProgressLabel, ProgressRoot, ProgressValueText } from "@mtg-art/ui/progress";
import { ScrollArea } from "@mtg-art/ui/scroll-area";
import { SegmentedControl } from "@mtg-art/ui/segmented-control";
import { Skeleton } from "@mtg-art/ui/skeleton";
import { Tooltip } from "@mtg-art/ui/tooltip";
import { showError, showSuccess } from "@/notify";
import {
  artSources,
  findLargerCopy,
  type JobView,
  openFoundPage,
  knownSourceName,
  saveArtFrom,
  sendToCardAnvil,
  SITE_NAMES,
  startRun,
  useCardAnvil,
  useLayout,
  useRun,
  useSettings,
} from "@/store";
import { findOption } from "@/utils/options";

/** Where a saved image came from, as the table names it. */
const SOURCE_LABELS: Record<ArtSource, string> = {
  mtgpics: "MTGPics",
  scryfall: "Scryfall",
  web: "Found",
};

type Filter = "all" | "failed" | ArtSource;

/** The table's filters, each with the jobs it shows. */
const FILTERS: {
  value: Filter;
  label: string;
  matches: (status: JobStatus) => boolean;
}[] = [
  { value: "all", label: "All", matches: () => true },
  { value: "failed", label: "Failed", matches: (status) => isFailed(status) },
  ...(["scryfall", "mtgpics", "web"] as const).map((source) => ({
    value: source,
    label: SOURCE_LABELS[source],
    matches: (status: JobStatus) => hasSource(status, source),
  })),
];

/** Room at the table's end for the scroll area's scrollbar, which is drawn over
 * its edge rather than beside it. */
const SCROLLBAR_ROOM_PX = 10;

/** The run panel's padding, in rem, each side. */
const PANEL_PADDING_REM = 1.25;

/** How far an artist's line is set in, in rem, to line up with its source
 * button's text. */
const ARTIST_INSET_REM = 0.5;

/** How wide an Image cell must be to hold a source button and the six buttons
 * that look for a larger copy on one line. Below it, they fold into a menu. */
const INLINE_SEARCHES_WIDTH = "20rem";

/** The status mark's and thumbnail's columns together, in rem. */
const FIXED_COLUMNS_REM = 7;

/** A cell's padding either side, together, in rem (the `sm` table's `px="2"`). */
const CELL_PADDING_REM = 1;

/** What sits beside a row's first name, in rem: its two `2xs` icon buttons and
 * the gap before them. */
const NAME_BUTTONS_REM = 3.25;

/** The Card column is never narrower than this, in rem, however short its names. */
const CARD_FLOOR_REM = 12;

/** The gap between the things on an image's line, in rem (its `HStack`'s `gap="1"`). */
const IMAGE_LINE_GAP_REM = 0.25;

/** A `2xs` icon button's width, in rem. */
const ICON_BUTTON_REM = 1.5;

/** An Image cell's padding before its line, in rem (after it is SCROLLBAR_ROOM_PX). */
const IMAGE_CELL_START_REM = 0.5;

/** The table's columns, as each row's grid lays them out: the status mark and
 * the thumbnail at their own widths; Image as wide as its buttons on one line
 * (with the page button some images have, and the cell's padding) when there's
 * room; and Card everything else, so a name wraps as little as it can. Card is
 * never narrower than its longest name needs to fit on two lines, nor Image than
 * its widest source button, whole (`--card-min` and `--image-min`, from
 * `useColumnWidths`); Image gives way down to that, folding its buttons into a
 * menu. The window is kept wide enough for both, so nothing is cut short and the
 * table doesn't scroll sideways; only in a window that can't be widened (one
 * maximized on a small screen, or until it's widened) does the table, never the
 * page, scroll sideways (`--table-min`). Every track's size is set by
 * the table's width and those minimums, never one cell's content, so separate
 * rows' grids line up. */
const COLUMNS = [
  /** A failed, partly done or cancelled card's mark. */
  "2rem",
  /** A thumbnail and its cell's padding. */
  "5rem",
  /** A file's name, beside its row's two buttons. */
  `minmax(var(--card-min, ${CARD_FLOOR_REM}rem), 1fr)`,
  /** A saved image's source button, its buttons and its artist. */
  `minmax(var(--image-min, 0px), calc(${INLINE_SEARCHES_WIDTH} + 3rem))`,
].join(" ");

/** A saved file's name, without its folder or extension, as the Card column shows it. */
function fileStem(path: string): string {
  const name = path.split(/[\\/]/).pop() ?? path;
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(0, dot) : name;
}

/** Where a saved file came from and its size in pixels, as its source button reads. */
function sourceLine(file: SavedFile): string {
  return `${SOURCE_LABELS[file.source]} · ${imageSize(file)}`;
}

/** A saved file's size in pixels, or a dash when its header couldn't be read. */
function imageSize(file: SavedFile): string {
  return file.size ? `${file.size.width} × ${file.size.height}` : "—";
}

/** A saved file's artist, after its face's name when its row has more than one
 * image, so each is still named. */
function artistLine(file: SavedFile, manyImages: boolean): string {
  return manyImages ? `${file.face} · ${file.artist}` : file.artist;
}

/** Every file the run has saved. */
function savedFiles(jobs: JobView[]): SavedFile[] {
  return jobs.flatMap((job) => (job.status.state === "done" ? job.status.files : []));
}

/** How many placeholder rows the table shows while the run is planned. */
const PLACEHOLDER_ROWS = 6;

export function RunView() {
  const { jobs, skipped, error, summary, running, folder, listFolder } = useRun();
  const outputDir = useSettings((state) => state.settings?.outputDir);
  const sending = useCardAnvil((state) => state.sending > 0);
  const [filter, setFilter] = useState<Filter>("all");

  if (jobs.length === 0 && !error && !running) {
    return (
      <EmptyState
        h="full"
        icon={<LuImageDown />}
        title="Nothing downloaded yet"
        description="Paste a card list, search Scryfall, or pick a preset or a deck, then download its art."
      />
    );
  }

  // Until the core has planned the run, the table holds placeholders the
  // shape of the rows to come.
  const starting = running && jobs.length === 0;
  const finished = jobs.filter((job) => isFinal(job.status)).length;
  const failed = jobs.filter((job) => isFailed(job.status));
  const filterItems = FILTERS.map((option) => ({
    value: option.value,
    label: `${option.label} ${jobs.filter((job) => option.matches(job.status)).length}`,
  }));
  // Taken from all the jobs, not just those shown, so filtering doesn't change them.
  const files = savedFiles(jobs);

  async function copyFailed() {
    await navigator.clipboard.writeText(failed.map((job) => job.line).join("\n"));
    showSuccess(`Copied ${failed.length} failed ${failed.length === 1 ? "card" : "cards"}`);
  }

  async function openFolder() {
    const path = folder ?? outputDir;
    if (!path) return;
    try {
      await api.openFolder(path);
    } catch (cause) {
      showError("Couldn't open the folder", cause);
    }
  }

  return (
    <Flex direction="column" h="full" p={`${PANEL_PADDING_REM}rem`} gap="4">
      {error && (
        <Alert status="error" title="The download couldn't start">
          {error}
        </Alert>
      )}

      {(jobs.length > 0 || starting) && (
        <Stack gap="3">
          <ProgressRoot value={starting ? null : finished} max={Math.max(jobs.length, 1)} size="sm">
            <HStack justify="space-between" mb="1">
              <ProgressLabel>
                {starting
                  ? "Getting the list ready…"
                  : running
                    ? "Downloading"
                    : summary?.cancelled
                      ? "Cancelled"
                      : "Finished"}
              </ProgressLabel>
              {!starting && (
                <ProgressValueText fontVariantNumeric="tabular-nums">
                  {finished} of {jobs.length} cards
                  {summary && !running && ` in ${formatSeconds(summary.seconds)}`}
                </ProgressValueText>
              )}
            </HStack>
            <ProgressBar />
          </ProgressRoot>

          <HStack gap="3" wrap="wrap">
            <SegmentedControl
              size="sm"
              fontVariantNumeric="tabular-nums"
              disabled={starting}
              value={filter}
              items={filterItems}
              onValueChange={(event) => {
                const chosen = findOption(FILTERS, event.value);
                if (chosen) setFilter(chosen);
              }}
            />
            <Spacer />
            {!running && failed.length > 0 && (
              <>
                <Button size="sm" variant="outline" onClick={() => void copyFailed()}>
                  <LuClipboardCopy /> Copy failed
                </Button>
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() =>
                    void startRun({
                      kind: "list",
                      text: failed.map((job) => job.line).join("\n"),
                      folder: listFolder,
                    })
                  }
                >
                  <LuRotateCcw /> Retry failed
                </Button>
              </>
            )}
            <Button size="sm" variant="outline" onClick={() => void openFolder()}>
              <LuFolderOpen /> Open folder
            </Button>
            <Button
              size="sm"
              variant="outline"
              disabled={running || files.length === 0 || sending}
              onClick={() => void sendToCardAnvil()}
            >
              <LuAnvil /> Send to Card Anvil
            </Button>
          </HStack>
          {skipped.length > 0 && (
            <Text fontSize="xs" color="fg.muted">
              {skipped.length === 1
                ? "Skipped a line that isn't a card: "
                : `Skipped ${skipped.length} lines that aren't cards: `}
              {skipped.map((line) => line.line).join(", ")}
            </Text>
          )}
        </Stack>
      )}

      <ScrollArea flex="1" minH="0" borderWidth="1px" rounded="md" orientation="both">
        <CardTable jobs={jobs} filter={filter} starting={starting} />
      </ScrollArea>
    </Flex>
  );
}

/** The table of cards: a row for each job the filter matches. Its columns are
 * never narrower than its names and source buttons need (see COLUMNS). */
function CardTable({
  jobs,
  filter,
  starting,
}: {
  jobs: JobView[];
  filter: Filter;
  starting: boolean;
}) {
  const shown = useMemo(() => {
    const active = FILTERS.find((option) => option.value === filter) ?? FILTERS[0];
    return active ? jobs.filter((job) => active.matches(job.status)) : jobs;
  }, [jobs, filter]);
  const table = useRef<HTMLTableElement>(null);
  useColumnWidths(table, jobs, shown);

  return (
    // No header: a row's thumbnail, file name and source say what each column is.
    // Each row is a grid (see COLUMNS), so the table and its body are blocks.
    <Table.Root
      ref={table}
      size="sm"
      interactive
      display="block"
      w="full"
      // Only when the window can't be widened enough; then this table scrolls, not the page.
      minW="var(--table-min, 0px)"
      aria-label="Cards"
      aria-busy={starting}
    >
      <Table.Body display="block">
        {starting
          ? Array.from({ length: PLACEHOLDER_ROWS }, (_, index) => <PlaceholderRow key={index} />)
          : shown.map((job) => <JobRow key={job.id} job={job} />)}
      </Table.Body>
    </Table.Root>
  );
}

/** A name the Card column shows, the weight it's set in, and whether it sits
 * beside its row's buttons. */
interface MeasuredName {
  text: string;
  weight: number;
  buttons: boolean;
}

/** Every name the jobs' rows show in the Card column, as `CardName` sets them. */
function cardNames(jobs: JobView[]): MeasuredName[] {
  return jobs.flatMap((job) =>
    rowLines(job).flatMap((line, index): MeasuredName[] => {
      switch (line.kind) {
        case "saved":
          // The first saved file's line is the one with the buttons.
          return [{ text: fileStem(line.file.path), weight: 500, buttons: index === 0 }];
        case "missing":
          return [{ text: line.face, weight: 400, buttons: false }];
        case "none":
          return index === 0 ? [{ text: job.label, weight: 500, buttons: false }] : [];
        case "waiting":
          return [];
      }
    }),
  );
}

/** How wide each name must be set to fit on two lines, by font and name, once
 * that font has loaded. Cleared when it grows large. */
const twoLineWidths = new Map<string, number>();

let measuring: CanvasRenderingContext2D | null | undefined;

/** How wide `text` must be set to fit on two lines: the wider of its two
 * parts at the break that evens them out best, breaking only at spaces. A name
 * with no space needs its whole width. A hyphen could break a line too, but a
 * browser doesn't break at every one, so it's left out, which errs wide. */
function twoLineWidth(context: CanvasRenderingContext2D, text: string): number {
  const width = (part: string) => context.measureText(part).width;
  let narrowest = width(text);
  for (const space of text.matchAll(/\s+/g)) {
    const first = text.slice(0, space.index);
    const second = text.slice(space.index + space[0].length);
    narrowest = Math.min(narrowest, Math.max(width(first), width(second)));
  }
  return narrowest;
}

/** Sets the table's columns' narrowest widths, in pixels (see COLUMNS), and
 * hands the run panel's to `useLayout`:
 *
 * - `--card-min`: wide enough for the run's longest name to fit on two lines,
 *   beside its row's buttons if it has them. Taken from all its jobs, so
 *   filtering doesn't change it.
 * - `--image-min`: wide enough for the widest image line the table shows, its
 *   source button whole and the buttons after it folded into a menu, with no
 *   room kept for a page button it doesn't have. Read from the source buttons
 *   themselves, which never shrink.
 *
 * Measured again when the jobs or the rows shown change, and once the table's
 * font has loaded. */
function useColumnWidths(
  table: React.RefObject<HTMLTableElement | null>,
  jobs: JobView[],
  shown: JobView[],
) {
  useLayoutEffect(() => {
    const element = table.current;
    measuring ??= document.createElement("canvas").getContext("2d");
    const context = measuring;
    if (!element || !context) return;
    let current = true;

    function measure() {
      if (!current || !element || !context) return;
      // The cells' font, which the names inherit.
      const style = getComputedStyle(element.querySelector("td") ?? element);
      if (twoLineWidths.size > 20_000) twoLineWidths.clear();
      const waitingFor = new Set<string>();
      let plain = 0;
      let beside = 0;
      for (const name of cardNames(jobs)) {
        const font = `${name.weight} ${style.fontSize} ${style.fontFamily}`;
        const key = `${font}\n${name.text}`;
        let width = twoLineWidths.get(key);
        if (width === undefined) {
          context.font = font;
          context.letterSpacing = style.letterSpacing === "normal" ? "0px" : style.letterSpacing;
          width = twoLineWidth(context, name.text);
          // Measured in a fallback font until the real one loads: not kept.
          if (document.fonts.check(font)) twoLineWidths.set(key, width);
          else waitingFor.add(font);
        }
        if (name.buttons) beside = Math.max(beside, width);
        else plain = Math.max(plain, width);
      }
      const rem = parseFloat(getComputedStyle(document.documentElement).fontSize);

      // The widest of the shown rows' image lines at their narrowest, its buttons
      // folded into a menu: its source button, whole, then the button that looks
      // for a larger copy, and the page button if it has one, with the gaps
      // between them (the spacer after the source button makes one more). None
      // when no row is shown.
      let imageLine = 0;
      const buttons = shown.length > 0 ? element.querySelectorAll("[data-source-button]") : [];
      for (const button of buttons) {
        const page = button.parentElement?.querySelector("[data-page-button]") ? 1 : 0;
        const rest = (IMAGE_LINE_GAP_REM * (2 + page) + ICON_BUTTON_REM * (1 + page)) * rem;
        imageLine = Math.max(imageLine, button.getBoundingClientRect().width + rest);
      }

      // A pixel to spare for rounding, so a name doesn't spill onto a third line.
      const cardMin = Math.max(
        CARD_FLOOR_REM * rem,
        Math.ceil(plain) + 1 + CELL_PADDING_REM * rem,
        Math.ceil(beside) + 1 + (CELL_PADDING_REM + NAME_BUTTONS_REM) * rem,
      );
      const imageMin = Math.ceil(imageLine) + IMAGE_CELL_START_REM * rem + SCROLLBAR_ROOM_PX;
      element.style.setProperty("--card-min", `${cardMin}px`);
      element.style.setProperty("--image-min", `${imageMin}px`);
      const tableMin = FIXED_COLUMNS_REM * rem + cardMin + imageMin;
      element.style.setProperty("--table-min", `${tableMin}px`);
      // The table's, its panel's padding and the border round the table.
      const runPanelMin = tableMin + 2 * PANEL_PADDING_REM * rem + 2;
      useLayout.setState({ runPanelMin: Math.ceil(runPanelMin) });

      // A font the names need but no text on the page has asked for yet.
      for (const font of waitingFor) void document.fonts.load(font);
    }

    measure();
    // The names were measured in a fallback font until the real one loads.
    document.fonts.addEventListener("loadingdone", measure);
    // And a source button can change size after it's measured (as its font
    // loads, say), so the Image column follows each one.
    const resized = new ResizeObserver(measure);
    for (const button of element.querySelectorAll("[data-source-button]")) {
      resized.observe(button);
    }
    return () => {
      current = false;
      document.fonts.removeEventListener("loadingdone", measure);
      resized.disconnect();
    };
  }, [table, jobs, shown]);

  // With no table, the panel needs no more room than any other.
  useEffect(() => () => useLayout.setState({ runPanelMin: 0 }), []);
}

/** One of the table's rows, its cells laid out by COLUMNS. */
function Row({ children }: { children: React.ReactNode }) {
  return (
    <Table.Row display="grid" gridTemplateColumns={COLUMNS}>
      {children}
    </Table.Row>
  );
}

/** One of a row's cells. Each is as tall as its row, so their borders line up. */
function Cell(props: Table.CellProps) {
  return <Table.Cell minW="0" {...props} />;
}

/** The height of each of a row's lines, its thumbnail's: one line per image,
 * level across the columns. */
const LINE = "12";

/** What one of a row's lines shows. */
type Line =
  /** An image still to come; `active` once its job is under way. */
  | { kind: "waiting"; active: boolean }
  | { kind: "saved"; file: SavedFile }
  /** A face no art was found for. */
  | { kind: "missing"; face: string }
  /** No image: the job failed or was cancelled. */
  | { kind: "none" };

/** A row's lines: one per image it saved, or will save once it's done, so the
 * row is its final height before its art arrives. */
function rowLines(job: JobView): Line[] {
  const { status } = job;
  if (status.state === "done") {
    return [
      ...status.files.map((file): Line => ({ kind: "saved", file })),
      ...status.missing.map((face): Line => ({ kind: "missing", face })),
    ];
  }
  const line: Line =
    status.state === "failed" || status.state === "cancelled"
      ? { kind: "none" }
      : { kind: "waiting", active: status.state !== "queued" };
  return Array.from({ length: Math.max(job.images ?? 1, 1) }, () => line);
}

/** A cell's lines, each as tall as a thumbnail. */
function Lines({
  lines,
  children,
}: {
  lines: Line[];
  children: (line: Line, index: number) => React.ReactNode;
}) {
  return (
    <Stack gap="1">
      {lines.map((line, index) => (
        <Flex key={line.kind === "saved" ? line.file.path : index} h={LINE} align="center" minW="0">
          {children(line, index)}
        </Flex>
      ))}
    </Stack>
  );
}

const JobRow = memo(function JobRow({ job }: { job: JobView }) {
  const { status } = job;
  const lines = rowLines(job);
  const manyImages = lines.length > 1;
  const first = status.state === "done" ? status.files[0] : undefined;

  return (
    <Row>
      <Cell pe="0">
        <StatusMark status={status} />
      </Cell>
      <Cell>
        <Lines lines={lines}>{(line) => <Thumbnail line={line} />}</Lines>
      </Cell>
      <Cell>
        <Lines lines={lines}>
          {(line, index) => (
            <HStack gap="1" flex="1" minW="0">
              <CardName job={job} line={line} index={index} />
              {first && index === 0 && (
                <HStack gap="0" flexShrink="0">
                  <RevealRowFile job={job} file={first} />
                  <SendRowToCardAnvil job={job} />
                </HStack>
              )}
            </HStack>
          )}
        </Lines>
      </Cell>
      <Cell pe={`${SCROLLBAR_ROOM_PX}px`}>
        <Lines lines={lines}>
          {(line, index) =>
            // A failed job's reason, where its art would be.
            status.state === "failed" && index === 0 ? (
              <Tooltip content={status.error}>
                <Text fontSize="sm" color="fg.error" lineClamp={2}>
                  {status.error}
                </Text>
              </Tooltip>
            ) : (
              <ImageLine job={job.id} line={line} manyImages={manyImages} />
            )
          }
        </Lines>
      </Cell>
    </Row>
  );
});

/** A line's name in the Card column: the file it saved, the face it found no
 * art for, or, for a card that failed or was cancelled, its label. Cut short
 * after two lines; the thumbnail's tooltip has the whole path. */
function CardName({ job, line, index }: { job: JobView; line: Line; index: number }) {
  switch (line.kind) {
    case "waiting":
      return (
        <Box flex="1">
          <TextPlaceholder active={line.active} w="40" />
        </Box>
      );
    case "saved":
      return (
        <Text flex="1" minW="0" fontWeight="medium" lineClamp={2}>
          {fileStem(line.file.path)}
        </Text>
      );
    case "missing":
      return (
        <Text flex="1" minW="0" color="fg.muted" lineClamp={2}>
          {line.face}
        </Text>
      );
    case "none":
      return index === 0 ? (
        <Text flex="1" minW="0" fontWeight="medium" lineClamp={2}>
          {job.label}
        </Text>
      ) : null;
  }
}

/** How a status that needs pointing out is marked: failed, partly done or cancelled. */
function statusMark(status: JobStatus): { icon: IconType; color: string; label: string } | null {
  switch (status.state) {
    case "failed":
      return { icon: LuCircleX, color: "fg.error", label: "Failed" };
    case "done":
      return status.missing.length > 0
        ? { icon: LuTriangleAlert, color: "fg.warning", label: "Partly done" }
        : null;
    case "cancelled":
      return { icon: LuBan, color: "fg.muted", label: "Cancelled" };
    default:
      return null;
  }
}

/** A row's status, as an icon level with its first line, when it needs pointing
 * out. A card still under way shows placeholders instead, and a done one nothing. */
function StatusMark({ status }: { status: JobStatus }) {
  const mark = statusMark(status);
  if (!mark) return null;
  const { icon: Icon, color, label } = mark;
  return (
    <Center h={LINE}>
      <Tooltip content={label}>
        <Center color={color}>
          <Icon aria-hidden />
          <VisuallyHidden>{label}</VisuallyHidden>
        </Center>
      </Tooltip>
    </Center>
  );
}

/** A row's button that shows its art in its folder, beside its Card Anvil
 * button as Open folder is beside Send to Card Anvil above the table. */
function RevealRowFile({ job, file }: { job: JobView; file: SavedFile }) {
  async function reveal() {
    try {
      await api.revealFile(file.path);
    } catch (cause) {
      showError("Couldn't show the file", cause);
    }
  }
  return (
    <Tooltip content="Show this card's art in its folder">
      <IconButton
        size="2xs"
        variant="ghost"
        aria-label={`Show ${job.label} in its folder`}
        onClick={() => void reveal()}
      >
        <LuFolderOpen />
      </IconButton>
    </Tooltip>
  );
}

/** A row the shape of a job's, while the run is planned. */
function PlaceholderRow() {
  return (
    <Row>
      <Cell pe="0" />
      <Cell>
        <Skeleton w="16" h={LINE} rounded="sm" />
      </Cell>
      <Cell display="flex" alignItems="center">
        <Skeleton h="4" w="80%" />
      </Cell>
      <Cell display="flex" alignItems="center" pe={`${SCROLLBAR_ROOM_PX}px`}>
        <Stack gap="2">
          <Skeleton h="4" w="32" />
          <Skeleton h="3" w="24" />
        </Stack>
      </Cell>
    </Row>
  );
}

/** Stands in for text still to come: pulsing once its job is under way, still before. */
function TextPlaceholder({ active, w }: { active: boolean; w: string }) {
  return active ? <Skeleton h="4" w={w} /> : <Skeleton h="4" w={w} variant="none" bg="bg.muted" />;
}

/** A line's thumbnail, or what stands in for it. */
function Thumbnail({ line }: { line: Line }) {
  switch (line.kind) {
    case "waiting":
      return line.active ? (
        <Skeleton w="16" h={LINE} rounded="sm" />
      ) : (
        <Skeleton w="16" h={LINE} rounded="sm" variant="none" bg="bg.muted" />
      );
    case "saved":
      return (
        <Tooltip
          content={<Text wordBreak="break-all">{line.file.path}</Text>}
          contentProps={{ maxW: "md" }}
        >
          <Box asChild w="16" h={LINE} rounded="sm" focusRing="outside">
            <button
              type="button"
              aria-label={`Show ${line.file.face}'s art in its folder`}
              onClick={() => void api.revealFile(line.file.path)}
            >
              <Image
                src={convertFileSrc(line.file.path)}
                alt=""
                w="full"
                maxW="none"
                h="full"
                objectFit="cover"
                rounded="sm"
                loading="lazy"
                cursor="pointer"
              />
            </button>
          </Box>
        </Tooltip>
      );
    case "missing":
    case "none":
      return (
        <Center w="16" h={LINE} rounded="sm" bg="bg.subtle" color="fg.subtle" aria-hidden>
          <LuImageOff />
        </Center>
      );
  }
}

/** A line's image: where it came from and its size, to choose another source
 * from, with what else can be done with it; and its artist below. */
function ImageLine({ job, line, manyImages }: { job: number; line: Line; manyImages: boolean }) {
  switch (line.kind) {
    case "waiting":
      return (
        <Stack gap="2" flex="1">
          <TextPlaceholder active={line.active} w="32" />
          <TextPlaceholder active={line.active} w="24" />
        </Stack>
      );
    case "saved": {
      const { file } = line;
      return (
        // FileAction's buttons fold into a menu when this is narrower than INLINE_SEARCHES_WIDTH.
        <Stack gap="0.5" flex="1" minW="0" containerType="inline-size">
          <HStack gap="1" minW="0">
            <SourceMenu job={job} file={file} />
            <Spacer />
            <FileAction job={job} file={file} />
          </HStack>
          {/* Cut short only if a face's name and artist outrun the column. */}
          <Text fontSize="xs" color="fg.muted" ps={`${ARTIST_INSET_REM}rem`} truncate>
            {artistLine(file, manyImages)}
          </Text>
        </Stack>
      );
    }
    case "missing":
      return (
        <Text fontSize="sm" color="fg.warning" lineClamp={2}>
          No art found for {line.face}
        </Text>
      );
    case "none":
      return null;
  }
}

/** A saved image's source and size, as a button that opens the places its art
 * is known to be, to save it again from one. */
function SourceMenu({ job, file }: { job: number; file: SavedFile }) {
  // Where its art is known to be; `null` while they're asked for.
  const [known, setKnown] = useState<KnownSource[] | null>(null);
  const choices = new Map<string, KnownSource>();

  async function load() {
    setKnown(null);
    setKnown(await artSources(job, file.faceIndex));
  }

  return (
    // Only mounted while open: a long list has a menu per image.
    <MenuRoot
      lazyMount
      unmountOnExit
      onOpenChange={(event) => {
        if (event.open) void load();
      }}
      onSelect={(event) => {
        const choice = choices.get(event.value);
        if (choice) void saveArtFrom(job, file.faceIndex, choice);
      }}
    >
      <MenuTrigger asChild>
        <Button
          size="2xs"
          variant="ghost"
          fontVariantNumeric="tabular-nums"
          fontWeight="normal"
          // Never cut short: the button recipe keeps it from shrinking, and
          // IMAGE_MIN keeps the column as wide as the widest, which this marks.
          data-source-button=""
          aria-label={`${sourceLine(file)}: choose where ${file.face}'s art comes from`}
        >
          {/* One flex item, so the button's gap doesn't fall around the dot. */}
          <span>
            <span>{SOURCE_LABELS[file.source]}</span> · <span>{imageSize(file)}</span>
          </span>
          <LuChevronDown />
        </Button>
      </MenuTrigger>
      <MenuContent>
        <MenuItemGroup title="Use the art from">
          {known === null ? (
            <MenuItem value="loading" disabled>
              <Spinner size="xs" /> Looking…
            </MenuItem>
          ) : (
            known.map((source, index) => {
              const value = String(index);
              choices.set(value, source);
              return (
                <MenuItem key={value} value={value} disabled={source.current}>
                  <Box w="4" flexShrink="0" aria-hidden>
                    {source.current && <LuCheck />}
                  </Box>
                  <Stack gap="0">
                    <Text>
                      {knownSourceName(source)}
                      {source.size && ` · ${source.size.width} × ${source.size.height}`}
                      {source.current && " (saved now)"}
                    </Text>
                    {source.site && (
                      <Text fontSize="xs" color="fg.muted">
                        Found from {SITE_NAMES[source.site]}
                      </Text>
                    )}
                  </Stack>
                </MenuItem>
              );
            })
          )}
        </MenuItemGroup>
      </MenuContent>
    </MenuRoot>
  );
}

/** A row's button that sends its art alone to Card Anvil, off while a send is on
 * its way. Its own component, so a send re-renders these buttons and not every row. */
function SendRowToCardAnvil({ job }: { job: JobView }) {
  const sending = useCardAnvil((state) => state.sending > 0);
  return (
    <Tooltip content="Send this card's art to Card Anvil">
      <IconButton
        size="2xs"
        variant="ghost"
        aria-label={`Send ${job.label} to Card Anvil`}
        disabled={sending}
        onClick={() => void sendToCardAnvil([job.id])}
      >
        <LuAnvil />
      </IconButton>
    </Tooltip>
  );
}

/** What MTGPics said of an artist's website: the site, `null` when it links
 * none, or `undefined` until the run has looked it up. */
type Website = string | null | undefined;

/** A website's host, as its button names it: `sebmckinnon.com`. */
function websiteHost(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return url;
  }
}

/** The places a larger copy of a saved image's art can be looked for, by logo. */
const SITES: {
  site: Site;
  icon: IconType;
  tip: (file: SavedFile, website: Website) => string;
}[] = [
  {
    site: "lens",
    icon: SiGooglelens,
    tip: () => "Search Google Lens for this art",
  },
  {
    site: "artstation",
    icon: SiArtstation,
    tip: (file) => `Look for ${file.artist} on ArtStation`,
  },
  {
    site: "deviantart",
    icon: SiDeviantart,
    tip: (file) => `Look for ${file.artist} on DeviantArt`,
  },
  {
    site: "pixiv",
    icon: SiPixiv,
    tip: (file) => `Look for ${file.artist} on Pixiv`,
  },
  {
    site: "instagram",
    icon: SiInstagram,
    tip: (file) => `Look for ${file.artist} on Instagram`,
  },
  {
    site: "website",
    icon: LuGlobe,
    tip: (file, website) =>
      website === null
        ? `MTGPics lists no website for ${file.artist}`
        : website
          ? `Open ${file.artist}'s website (${websiteHost(website)})`
          : `Open ${file.artist}'s website`,
  },
];

/** Whether `site` can't be opened for an artist: their website, when MTGPics
 * links none. */
function siteMissing(site: Site, website: Website): boolean {
  return site === "website" && website === null;
}

/** What MTGPics said of a saved image's artist's website, as the run reports it. */
function useWebsite(file: SavedFile): Website {
  return useRun((state) => state.websites[file.artist]);
}

/** Whether a saved image gets a button to open the page it was found on. */
function opensPage(file: SavedFile): boolean {
  return file.source === "web" && Boolean(file.page);
}

/** What can be done with a saved image beyond showing it: look for a larger
 * copy of its art, and for one found on the web, open the page it came from. */
function FileAction({ job, file }: { job: number; file: SavedFile }) {
  return (
    <>
      <HStack gap="0" flexShrink="0" css={{ [NARROW]: { display: "none" } }}>
        <SiteButtons job={job} file={file} />
      </HStack>
      <Box flexShrink="0" css={{ [WIDE]: { display: "none" } }}>
        <SitesMenu job={job} file={file} />
      </Box>
      {opensPage(file) && (
        <Tooltip content="Open the page it came from">
          <IconButton
            size="2xs"
            variant="ghost"
            flexShrink="0"
            // Counted in the Image column's narrowest only where there is one.
            data-page-button=""
            aria-label={`Open the page ${file.face}'s art came from`}
            onClick={() => void openFoundPage(job, file.faceIndex)}
          >
            <LuExternalLink />
          </IconButton>
        </Tooltip>
      )}
    </>
  );
}

/** An Image cell too narrow for the buttons that look for a larger copy on one
 * line, and one that isn't. The cell's lines are the container. */
const NARROW = `@container (width < ${INLINE_SEARCHES_WIDTH})`;
const WIDE = `@container (width >= ${INLINE_SEARCHES_WIDTH})`;

/** A button for each place to look for a larger copy of a saved image's art. */
function SiteButtons({ job, file }: { job: number; file: SavedFile }) {
  const website = useWebsite(file);
  return SITES.map(({ site, icon: Icon, tip }) => {
    const missing = siteMissing(site, website);
    const button = (
      <IconButton
        size="2xs"
        variant="ghost"
        aria-label={`${tip(file, website)}, for ${file.face}`}
        disabled={missing}
        onClick={() => void findLargerCopy(job, file.faceIndex, site)}
      >
        {/* Simple Icons' logos are role="img"; the button's label names them. */}
        <Icon aria-hidden />
      </IconButton>
    );
    return (
      <Tooltip key={site} content={tip(file, website)}>
        {/* A disabled button gets no pointer events, so its tooltip hangs on a span. */}
        {missing ? (
          <Box as="span" display="inline-flex">
            {button}
          </Box>
        ) : (
          button
        )}
      </Tooltip>
    );
  });
}

/** The places to look for a larger copy of a saved image's art, as a menu, for
 * a column too narrow for a button each. */
function SitesMenu({ job, file }: { job: number; file: SavedFile }) {
  const website = useWebsite(file);
  return (
    // Only mounted while open: a long list has a menu per image.
    <MenuRoot
      lazyMount
      unmountOnExit
      onSelect={(event) => {
        const chosen = SITES.find(({ site }) => site === event.value);
        if (chosen) void findLargerCopy(job, file.faceIndex, chosen.site);
      }}
    >
      <MenuTrigger asChild>
        <IconButton
          size="2xs"
          variant="ghost"
          aria-label={`Look for a larger copy of ${file.face}'s art`}
        >
          <LuSearch />
        </IconButton>
      </MenuTrigger>
      <MenuContent>
        <MenuItemGroup title="Look for a larger copy">
          {SITES.map(({ site, icon: Icon, tip }) => (
            <MenuItem key={site} value={site} disabled={siteMissing(site, website)}>
              <Icon aria-hidden />
              {tip(file, website)}
            </MenuItem>
          ))}
        </MenuItemGroup>
      </MenuContent>
    </MenuRoot>
  );
}

function isFinal(status: JobStatus): boolean {
  return status.state === "done" || status.state === "failed" || status.state === "cancelled";
}

/** Failed outright, or done with some faces missing. */
function isFailed(status: JobStatus): boolean {
  return status.state === "failed" || (status.state === "done" && status.missing.length > 0);
}

function hasSource(status: JobStatus, source: ArtSource): boolean {
  return status.state === "done" && status.files.some((file) => file.source === source);
}

function formatSeconds(seconds: number): string {
  if (seconds < 60) return `${seconds.toFixed(1)}s`;
  return `${Math.floor(seconds / 60)}m ${Math.round(seconds % 60)}s`;
}

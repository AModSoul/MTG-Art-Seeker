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
import { memo, useState } from "react";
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
const SCROLLBAR_ROOM = "10px";

/** How far an artist's line is set in, in rem, to line up with its source
 * button's text. */
const ARTIST_INSET_REM = 0.5;

/** How wide an Image cell must be to hold a source button and the six buttons
 * that look for a larger copy on one line. Below it, they fold into a menu. */
const INLINE_SEARCHES_WIDTH = "20rem";

/** The table's columns, as each row's grid lays them out: the status mark and
 * the thumbnail at their own widths; Image as wide as its buttons on one line
 * (with the page button some images have, and the cell's padding) when there's
 * room; and Card everything else, so a name wraps as little as it can. In a
 * narrow window Card keeps its minimum and Image gives way, folding its buttons
 * into a menu. Every track's size is set by the table's width, never a cell's
 * content, so separate rows' grids line up. The table is always as wide as the
 * panel, never wider, so it never scrolls sideways. */
const COLUMNS = [
  /** A failed, partly done or cancelled card's mark. */
  "2rem",
  /** A thumbnail and its cell's padding. */
  "5rem",
  /** A file's name, beside its row's two buttons. */
  "minmax(12rem, 1fr)",
  /** A saved image's source button, its buttons and its artist. */
  `minmax(0, calc(${INLINE_SEARCHES_WIDTH} + 3rem))`,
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
  const active = FILTERS.find((option) => option.value === filter) ?? FILTERS[0];
  const shown = active ? jobs.filter((job) => active.matches(job.status)) : jobs;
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
    <Flex direction="column" h="full" p="5" gap="4">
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

      <ScrollArea flex="1" minH="0" borderWidth="1px" rounded="md">
        {/* No header: a row's thumbnail, file name and source say what each column is.
            Each row is a grid (see COLUMNS), so the table and its body are blocks. */}
        <Table.Root
          size="sm"
          interactive
          display="block"
          w="full"
          aria-label="Cards"
          aria-busy={starting}
        >
          <Table.Body display="block">
            {starting
              ? Array.from({ length: PLACEHOLDER_ROWS }, (_, index) => (
                  <PlaceholderRow key={index} />
                ))
              : shown.map((job) => <JobRow key={job.id} job={job} />)}
          </Table.Body>
        </Table.Root>
      </ScrollArea>
    </Flex>
  );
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
      <Cell pe={SCROLLBAR_ROOM}>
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
      <Cell display="flex" alignItems="center" pe={SCROLLBAR_ROOM}>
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
          minW="0"
          aria-label={`${sourceLine(file)}: choose where ${file.face}'s art comes from`}
        >
          {/* Cut short when the column is too narrow for it and the buttons after it. */}
          <Box as="span" truncate>
            <span>{SOURCE_LABELS[file.source]}</span> · <span>{imageSize(file)}</span>
          </Box>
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

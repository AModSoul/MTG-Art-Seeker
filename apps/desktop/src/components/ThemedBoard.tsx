import {
  Badge,
  Box,
  Button,
  Flex,
  Heading,
  HStack,
  IconButton,
  Spacer,
  Text,
} from "@chakra-ui/react";
import { useEffect, useRef, useState } from "react";
import { LuArrowLeft, LuCopy, LuSearch, LuSend, LuSquare } from "react-icons/lu";

import type { Board } from "@/bindings/Board";
import type { BoardRow } from "@/bindings/BoardRow";
import { type Searching, ThemedArtList } from "@/components/ThemedArtList";
import { ThemedCardList } from "@/components/ThemedCardList";
import { ThemedOptions } from "@/components/ThemedOptions";
import { ThemedPreview } from "@/components/ThemedPreview";
import { showInfo } from "@/notify";
import { useCardAnvil } from "@/store";
import {
  ART_LIST_WIDTH,
  closeBoard,
  copyCredits,
  correctCard,
  pickFound,
  searchDeck,
  searchRow,
  sendBoard,
  stopSearch,
  useThemed,
  useThemedLayout,
} from "@/themedStore";
import { hasShape, SHAPES, type ShapeFilter } from "@/utils/foundArt";
import { type Picture, picturesOf } from "@/utils/pictures";
import { artOf, isWanting, sortRows } from "@/utils/themedRows";
import {
  Splitter,
  SplitterContext,
  SplitterPanel,
  SplitterResizeTrigger,
} from "@mtg-art/ui/splitter";
import { Tooltip } from "@mtg-art/ui/tooltip";

/** The card a deck opens on: the first that needs art, or else the first. */
function firstToOpen(rows: BoardRow[]): number {
  const placed = sortRows(
    rows.map((row, at) => ({ row, at })),
    "wanting",
  );
  return placed[0]?.at ?? 0;
}

/** What the user is doing for a card, kept while they look at others. */
interface CardWork {
  /** What to look for, once they've typed it. */
  words?: string;
  searching?: Searching;
  /** Whether a picture is being saved as its art. */
  saving?: boolean;
  /** The right name for one that no card has, once they've typed it. */
  name?: string;
  /** Whether that's being looked up. */
  correcting?: boolean;
}

/** A themed deck: its cards, and for the one that's open, its art and what else was found. */
export function ThemedBoard({ board }: { board: Board }) {
  const [at, setAt] = useState(() => firstToOpen(board.rows));
  const [work, setWork] = useState<Record<number, CardWork>>({});
  const [shape, setShape] = useState<ShapeFilter>("any");
  useTellOfHidden(board.id, shape);
  const row = board.rows[at];

  return (
    <Flex direction="column" h="full">
      <BoardHeader board={board} />
      <Flex flex="1" minH="0">
        <ThemedCardList
          board={board}
          open={at}
          isSearching={(card) => work[card]?.searching !== undefined}
          onOpen={setAt}
        />
        {row && (
          <OpenCard
            board={board}
            row={row}
            at={at}
            work={work[at] ?? {}}
            onWork={(change) => setWork((all) => ({ ...all, [at]: { ...all[at], ...change } }))}
            shape={shape}
            onShape={setShape}
          />
        )}
      </Flex>
    </Flex>
  );
}

/** Says so when more pictures were found for a card, and all of them are of shapes that aren't
 * shown. */
function useTellOfHidden(boardId: string, shape: ShapeFilter) {
  const added = useThemed((state) => (state.added?.board === boardId ? state.added : null));
  const told = useRef(added);
  useEffect(() => {
    if (told.current === added) return;
    told.current = added;
    if (!added) return;
    const more = (useThemed.getState().found[boardId]?.[added.row] ?? []).slice(added.from);
    if (more.length === 0 || more.some((art) => hasShape(art, shape))) return;
    // The toaster renders at once, which an effect can't.
    queueMicrotask(() => showInfo(`Found ${more.length} more, in other shapes than ${shape}`));
  }, [added, boardId, shape]);
}

/** What the deck is, and what can be done with the whole of it. */
function BoardHeader({ board }: { board: Board }) {
  const sending = useCardAnvil((state) => state.sending > 0);
  const hasPicks = board.rows.some((row) => artOf(row) !== null);
  return (
    <HStack px="3" py="2" gap="2" borderBottomWidth="1px" flexWrap="wrap">
      <Tooltip content="All themed decks">
        <IconButton
          size="sm"
          variant="ghost"
          aria-label="Back to all themed decks"
          onClick={closeBoard}
        >
          <LuArrowLeft />
        </IconButton>
      </Tooltip>
      <Heading as="h2" size="md" truncate>
        {board.title || "Untitled deck"}
      </Heading>
      {board.theme.name && (
        <Text color="fg.muted" truncate>
          {board.theme.name}
        </Text>
      )}
      {board.theme.shape && (
        <Tooltip content="No other shape is looked for, unless a card says so. Change it in the search options.">
          <Badge tabIndex={0}>
            {SHAPES.find(({ value }) => value === board.theme.shape)?.label} art
          </Badge>
        </Tooltip>
      )}
      <ThemedOptions board={board} />
      <Spacer />
      <DeckSearch board={board} />
      <Button size="sm" variant="outline" disabled={!hasPicks} onClick={() => void copyCredits()}>
        <LuCopy /> Copy credits
      </Button>
      <Button size="sm" disabled={!hasPicks} loading={sending} onClick={() => void sendBoard()}>
        <LuSend /> Send to Card Anvil
      </Button>
    </HStack>
  );
}

/** Looks for every card's art at once, or says how that's going. */
function DeckSearch({ board }: { board: Board }) {
  const search = useThemed((state) => (state.search?.board === board.id ? state.search : null));
  if (search) {
    return (
      <HStack gap="2">
        <Text as="output" fontSize="sm" color="fg.muted" fontVariantNumeric="tabular-nums">
          {search.total === null ? "Searching…" : `Searched ${search.done} of ${search.total}`}
        </Text>
        <Button size="sm" variant="outline" onClick={() => void stopSearch()}>
          <LuSquare /> Stop
        </Button>
      </HStack>
    );
  }
  const canSearch = board.rows.some((row) => row.face && isWanting(row) && row.wishes.length > 0);
  return (
    <Tooltip content="Looks for each card that needs art, and shows small pictures to choose from.">
      <Button size="sm" variant="outline" disabled={!canSearch} onClick={() => void searchDeck()}>
        <LuSearch /> Search for all
      </Button>
    </Tooltip>
  );
}

/** The card that's open: one of its pictures, large, beside the rest, with a line between them to
 * drag. */
function OpenCard({
  board,
  row,
  at,
  work,
  onWork,
  shape,
  onShape,
}: {
  board: Board;
  row: BoardRow;
  at: number;
  work: CardWork;
  onWork: (change: CardWork) => void;
  shape: ShapeFilter;
  onShape: (shape: ShapeFilter) => void;
}) {
  const found = useThemed((state) => state.found[board.id]?.[at]);
  const wanted = useThemed((state) => state.foundShapes[board.id]?.[at] ?? null);
  const chosen = useThemed((state) => state.chosen[board.id]?.[at]);
  const pick = artOf(row);
  const words = work.words ?? row.wishes[0]?.name ?? "";
  const { searching } = work;

  // The picture the user went to, until they open another card. Art that has just been saved, from
  // wherever it is, is then what's to be seen.
  const [viewing, setViewing] = useState<Picture["key"] | null>(null);
  const [last, setLast] = useState({ at, version: pick?.version });
  if (last.at !== at || last.version !== pick?.version) {
    setLast({ at, version: pick?.version });
    setViewing(null);
  }

  const pictures =
    row.face === null || row.idea === "keepOriginal"
      ? []
      : picturesOf(
          found ?? [],
          pick,
          chosen?.version === pick?.version ? (chosen?.id ?? null) : null,
          shape,
        );
  const shown =
    pictures.find(({ key }) => key === viewing) ??
    pictures.find((picture) => picture.pick) ??
    pictures[0];
  const place = shown ? pictures.indexOf(shown) : 0;

  /** Goes to the next picture, or the one before, and round at the ends. */
  function step(by: 1 | -1) {
    const next = pictures[(place + by + pictures.length) % pictures.length];
    if (next) setViewing(next.key);
  }

  function onKeyDown(event: React.KeyboardEvent<HTMLElement>) {
    const { target } = event;
    // The line between the panels moves by them too, and in a field they move through what's typed.
    if (event.defaultPrevented || target instanceof HTMLInputElement) return;
    // A menu's keys come here as well, though it opens elsewhere in the page.
    if (!(target instanceof Node && event.currentTarget.contains(target))) return;
    if (event.key === "ArrowLeft") step(-1);
    if (event.key === "ArrowRight") step(1);
  }

  async function search(what: Searching) {
    if (!words.trim() || searching) return;
    onWork({ searching: what });
    await searchRow(at, words, what === "more");
    onWork({ searching: undefined });
  }

  async function use(id: number) {
    onWork({ saving: true });
    await pickFound(at, id);
    onWork({ saving: false });
  }

  async function correct(name: string) {
    onWork({ correcting: true });
    await correctCard(at, name);
    onWork({ correcting: false });
  }

  return (
    // It takes the focus from what can't keep it, as a button that's clicked can't in WebKit, for
    // the arrow keys to work from there.
    <Box flex="1" minW="0" tabIndex={-1} outline="none" onKeyDown={onKeyDown}>
      <ResizablePanels
        preview={
          <ThemedPreview
            row={row}
            at={at}
            shown={shown}
            place={place}
            count={pictures.length}
            found={found?.length}
            wanted={wanted}
            shape={shape}
            searching={searching !== undefined}
            saving={work.saving ?? false}
            rightName={work.name ?? row.name}
            correcting={work.correcting ?? false}
            onStep={step}
            onPick={(id) => void use(id)}
            onShowEveryShape={() => onShape("any")}
            onRightName={(name) => onWork({ name })}
            onCorrect={(name) => void correct(name)}
          />
        }
        list={
          <ThemedArtList
            row={row}
            at={at}
            theme={board.theme}
            words={words}
            onWords={(typed) => onWork({ words: typed })}
            searching={searching}
            onSearch={(what) => void search(what)}
            found={found}
            wanted={wanted}
            pictures={pictures}
            shown={shown}
            shape={shape}
            onShape={onShape}
            onView={(picture) => setViewing(picture.key)}
          />
        }
      />
    </Box>
  );
}

/** The preview and the art list. The list keeps its width as the window's changes, and the line
 * between them goes back to where it started when it's double-clicked. */
function ResizablePanels({ preview, list }: { preview: React.ReactNode; list: React.ReactNode }) {
  const width = useThemedLayout((state) => state.artWidth);
  const root = useRef<HTMLDivElement>(null);
  // The list's share of the whole, now and where the user left it: `onResizeEnd` gives what it was
  // last dragged to, though the window may have changed since. That's what it was if the whole
  // changes along with it.
  const share = useRef({ now: 0, left: 0, of: 0 });
  useEffect(() => {
    share.current.of = root.current?.offsetWidth ?? 0;
  }, []);
  return (
    <Splitter
      ref={root}
      h="full"
      panels={[
        { id: "preview", minSize: "320px" },
        { id: "list", minSize: "300px", resizeBehavior: "preserve-pixel-size" },
      ]}
      defaultSize={["1fr", `${width}px`]}
      onResize={({ size: [, now = 0] }) => {
        const of = root.current?.offsetWidth ?? 0;
        const isWindows = of !== share.current.of;
        share.current = { now, left: isWindows ? now : share.current.left, of };
      }}
      onResizeEnd={() => {
        const { now, left, of } = share.current;
        // A click on the line moves nothing.
        if (now === left) return;
        share.current.left = now;
        useThemedLayout.setState({ artWidth: Math.round((of * now) / 100) });
      }}
    >
      <SplitterPanel id="preview" display="flex">
        {preview}
      </SplitterPanel>
      <SplitterContext>
        {({ setSizes }) => (
          <SplitterResizeTrigger
            id="preview:list"
            aria-label="Resize the preview and the pictures"
            onDoubleClick={() => {
              setSizes(["1fr", `${ART_LIST_WIDTH}px`]);
              useThemedLayout.setState({ artWidth: ART_LIST_WIDTH });
            }}
          />
        )}
      </SplitterContext>
      <SplitterPanel id="list" display="flex">
        {list}
      </SplitterPanel>
    </Splitter>
  );
}

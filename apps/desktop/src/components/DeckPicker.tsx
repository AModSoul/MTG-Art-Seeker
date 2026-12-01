import {
  Box,
  Button,
  Center,
  Flex,
  HStack,
  IconButton,
  Image,
  Input,
  SimpleGrid,
  Stack,
  Text,
  VisuallyHidden,
} from "@chakra-ui/react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { LuGrid2X2, LuLayoutList, LuPackage, LuX } from "react-icons/lu";
import { useShallow } from "zustand/react/shallow";

import { api } from "@/api";
import type { DeckSearch } from "@/bindings/DeckSearch";
import type { DeckSummary } from "@/bindings/DeckSummary";
import { DataListItem, DataListRoot } from "@mtg-art/ui/data-list";
import { RadioCardItem, RadioCardLabel, RadioCardRoot } from "@mtg-art/ui/radio-card";
import { ScrollArea } from "@mtg-art/ui/scroll-area";
import { SegmentedControl } from "@mtg-art/ui/segmented-control";
import { Skeleton } from "@mtg-art/ui/skeleton";
import { Tooltip } from "@mtg-art/ui/tooltip";
import { errorText } from "@/notify";
import { type DeckView, type PickedDeck, useInput } from "@/store";
import { findOption, type Option } from "@/utils/options";

/** How many decks are shown at first, and how many more each "Show more" adds. */
export const DECK_PAGE = 40;

/** How many placeholder tiles stand in for the decks while MTGJSON's list is fetched. */
const PLACEHOLDER_TILES = 6;

/** How each way of laying out the decks does it: how many to a row, and how big a deck's
 * box picture is. Its width is "full" in a tile, which it spans, and fixed beside its text
 * in a list. */
const LAYOUTS: Record<DeckView, { columns: number; boxH: string; boxW: string }> = {
  grid: { columns: 2, boxH: "40", boxW: "full" },
  list: { columns: 1, boxH: "16", boxW: "12" },
};

/** The ways to lay out the decks, as the buttons beside their count name them. */
const VIEWS: Option<DeckView>[] = [
  { value: "grid", label: "Grid" },
  { value: "list", label: "List" },
];

const VIEW_ICONS: Record<DeckView, React.ReactNode> = {
  grid: <LuGrid2X2 />,
  list: <LuLayoutList />,
};

/** The buttons that lay out the decks, each an icon named for screen readers. */
const VIEW_ITEMS = VIEWS.map((view) => ({
  value: view.value,
  label: (
    <>
      {VIEW_ICONS[view.value]}
      <VisuallyHidden>{view.label}</VisuallyHidden>
    </>
  ),
}));

/** Every precon MTGJSON lists, each with a picture of its box, laid out as the user
 * chooses, and a search above them in Scryfall's words. */
export function DeckPicker() {
  // Only its own: what's typed in the card list doesn't draw these again.
  const { deckQuery, deck, savedView, setInput } = useInput(
    useShallow((state) => ({
      deckQuery: state.deckQuery,
      deck: state.deck,
      savedView: state.deckView,
      setInput: state.setInput,
    })),
  );
  // What was saved may be a layout there no longer is.
  const deckView = findOption(VIEWS, savedView) ?? "grid";
  const layout = LAYOUTS[deckView];
  const [limit, setLimit] = useState(DECK_PAGE);
  const found = useDeckSearch(deckQuery, limit);

  return (
    <Stack gap="3" flex="1" minH="0">
      <Input
        value={deckQuery}
        onChange={(event) => {
          setLimit(DECK_PAGE);
          setInput({ deckQuery: event.target.value });
        }}
        placeholder="set:eoc   t:commander   year>=2024"
        aria-label="Search the precon decks"
        fontFamily="mono"
        spellCheck={false}
      />
      <HStack gap="3">
        <SegmentedControl
          size="xs"
          aria-label="Lay out the decks"
          value={deckView}
          items={VIEW_ITEMS}
          onValueChange={(event) => {
            const chosen = findOption(VIEWS, event.value);
            if (chosen) setInput({ deckView: chosen });
          }}
        />
        <SearchSummary found={found} />
      </HStack>
      {/* Room at the end for the scrollbar, so it doesn't cover the tiles. */}
      <ScrollArea flex="1" minH="0" mx="-1" contentProps={{ ps: "1", pe: "3" }}>
        {!found.search && !found.error && <PlaceholderTiles view={deckView} />}
        {found.search && found.search.decks.length > 0 && (
          <Stack gap="3" pb="1">
            <RadioCardRoot
              value={deck?.fileName ?? null}
              onValueChange={(event) => {
                const summary = found.search?.decks.find((d) => d.fileName === event.value);
                if (!summary) return;
                setInput({
                  deck: {
                    fileName: summary.fileName,
                    name: summary.name,
                    code: summary.code,
                    setName: summary.setName,
                  },
                  deckFolder: summary.name,
                });
              }}
              orientation={deckView === "list" ? "horizontal" : "vertical"}
              size="sm"
            >
              <RadioCardLabel srOnly>Precon decks</RadioCardLabel>
              <SimpleGrid columns={layout.columns} gap="2">
                {found.search.decks.map((summary) => (
                  <DeckTile key={summary.fileName} deck={summary} view={deckView} />
                ))}
              </SimpleGrid>
            </RadioCardRoot>
            {found.search.total > found.search.decks.length && (
              <Button
                size="sm"
                variant="outline"
                loading={found.loading}
                onClick={() => setLimit((shown) => shown + DECK_PAGE)}
              >
                Show more
              </Button>
            )}
          </Stack>
        )}
      </ScrollArea>
      {deck && <PickedDeckLine deck={deck} onClear={() => setInput({ deck: null })} />}
    </Stack>
  );
}

interface Found {
  search: DeckSearch | null;
  loading: boolean;
  error: string | null;
}

function SearchSummary({ found }: { found: Found }) {
  if (found.error) {
    return (
      <Text fontSize="sm" color="fg.error">
        {found.error}
      </Text>
    );
  }
  if (!found.search) {
    return (
      <Text fontSize="sm" color="fg.muted">
        Getting the list of decks from MTGJSON…
      </Text>
    );
  }
  const { total } = found.search;
  return (
    <Text fontSize="sm" color="fg.muted">
      {total === 0
        ? "No decks match"
        : `${total.toLocaleString()} ${total === 1 ? "deck" : "decks"}`}
    </Text>
  );
}

/** Tiles the shape of the decks', while MTGJSON's list is fetched, laid out as
 * they'll be: a box and two lines of text, in a card's border. */
function PlaceholderTiles({ view }: { view: DeckView }) {
  const layout = LAYOUTS[view];
  const list = view === "list";
  return (
    <SimpleGrid columns={layout.columns} gap="2" pb="1" aria-hidden>
      {Array.from({ length: PLACEHOLDER_TILES }, (_, index) => (
        <Flex
          key={index}
          direction={list ? "row" : "column"}
          align={list ? "center" : "stretch"}
          gap="1.5"
          p="3"
          borderWidth="1px"
          rounded="l2"
        >
          <Skeleton h={layout.boxH} w={layout.boxW} flexShrink="0" rounded="sm" />
          <Stack gap="1.5" flex="1">
            <Skeleton h="4" w="80%" />
            <Skeleton h="4" w="60%" />
          </Stack>
        </Flex>
      ))}
    </SimpleGrid>
  );
}

/** A deck to pick: its box, its name and its set, and what kind of deck it is
 * on hover. In a tile its box is above its name and set; in a list, beside
 * them. */
function DeckTile({ deck, view }: { deck: DeckSummary; view: DeckView }) {
  const name = (
    <Text as="span" lineClamp={2}>
      {deck.name}
    </Text>
  );
  const box = <DeckBox deck={deck} view={view} />;
  // A list row is its own: the box, then its name over its set, both centred on the row and
  // set from its start. A card's own row would centre the text too, away from the box.
  const parts =
    view === "list"
      ? {
          label: (
            <HStack as="span" gap="3" textAlign="start">
              {box}
              <Stack as="span" gap="0.5" minW="0">
                {name}
                <Text as="span" color="fg.muted" textStyle="xs" lineClamp={1}>
                  {deck.setName}
                </Text>
              </Stack>
            </HStack>
          ),
        }
      : {
          icon: box,
          label: name,
          description: (
            <Text as="span" lineClamp={2}>
              {deck.setName}
            </Text>
          ),
        };
  return (
    <Tooltip content={deck.type}>
      {/* The tooltip's anchor: the item hands its ref to its hidden input. */}
      <Box display="flex">
        <RadioCardItem
          value={deck.fileName}
          flex="1"
          cursor="pointer"
          indicator={null}
          {...parts}
        />
      </Box>
    </Tooltip>
  );
}

/** Pictures already asked for, by deck: a path, or `null` for none. Kept
 * across searches so a deck seen once isn't asked about again. */
const boxes = new Map<string, string | null>();

/** The picture of a deck's box, asked for once it scrolls into view, and held
 * by a placeholder its size until it has loaded. */
function DeckBox({ deck, view }: { deck: DeckSummary; view: DeckView }) {
  const layout = LAYOUTS[view];
  const ref = useRef<HTMLDivElement>(null);
  const known = boxes.get(deck.fileName);
  const [path, setPath] = useState<string | null | undefined>(deck.hasBox ? known : null);
  const [loaded, setLoaded] = useState(false);

  useEffect(() => {
    if (path !== undefined || !ref.current) return;
    let current = true;
    const observer = new IntersectionObserver((entries) => {
      if (!entries.some((entry) => entry.isIntersecting)) return;
      observer.disconnect();
      api.deckBox(deck.fileName).then(
        (found) => {
          boxes.set(deck.fileName, found);
          if (current) setPath(found);
        },
        () => current && setPath(null),
      );
    });
    observer.observe(ref.current);
    return () => {
      current = false;
      observer.disconnect();
    };
  }, [deck.fileName, path]);

  return (
    <Skeleton
      ref={ref}
      loading={path === undefined || (path !== null && !loaded)}
      h={layout.boxH}
      w={layout.boxW}
      flexShrink="0"
      rounded="sm"
    >
      <Center h="full" rounded="sm" bg={path ? undefined : "bg.subtle"}>
        {path ? (
          <Image
            src={convertFileSrc(path)}
            alt={`The box of ${deck.name}`}
            maxH="full"
            maxW="full"
            objectFit="contain"
            onLoad={() => setLoaded(true)}
            // A picture that won't load is no picture.
            onError={() => setPath(null)}
          />
        ) : (
          <Box color="fg.subtle" fontSize={view === "grid" ? "3xl" : "xl"} aria-hidden>
            <LuPackage />
          </Box>
        )}
      </Center>
    </Skeleton>
  );
}

function PickedDeckLine({ deck, onClear }: { deck: PickedDeck; onClear: () => void }) {
  return (
    <HStack gap="2" borderTopWidth="1px" pt="2">
      <DataListRoot flex="1" minW="0">
        <DataListItem
          label="Picked"
          value={
            <Tooltip content={`${deck.name} · ${deck.setName}`}>
              <Text fontWeight="medium" truncate>
                {deck.name}{" "}
                <Text as="span" color="fg.muted" fontWeight="normal">
                  ({deck.code})
                </Text>
              </Text>
            </Tooltip>
          }
        />
      </DataListRoot>
      <IconButton size="xs" variant="ghost" aria-label="Unpick the deck" onClick={onClear}>
        <LuX />
      </IconButton>
    </HStack>
  );
}

/** The decks `query` matches, asked for a moment after typing stops. The last
 * answer stays shown while the next is on its way. */
function useDeckSearch(query: string, limit: number): Found {
  const asked = `${limit}:${query.trim()}`;
  const [answer, setAnswer] = useState<{
    asked: string;
    search: DeckSearch | null;
    error: string | null;
  } | null>(null);
  useEffect(() => {
    let current = true;
    const timer = setTimeout(() => {
      api.searchDecks(query.trim(), limit).then(
        (search) => current && setAnswer({ asked, search, error: null }),
        (error: unknown) => current && setAnswer({ asked, search: null, error: errorText(error) }),
      );
    }, 200);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [asked, query, limit]);
  return {
    search: answer?.search ?? null,
    error: answer?.error ?? null,
    loading: answer?.asked !== asked,
  };
}

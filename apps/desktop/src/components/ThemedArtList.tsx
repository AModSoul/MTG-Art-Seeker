import {
  Badge,
  Box,
  Button,
  Center,
  Flex,
  HStack,
  Image,
  Input,
  Spinner,
  Stack,
  Text,
} from "@chakra-ui/react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { LuExternalLink, LuImagePlus, LuSearch } from "react-icons/lu";

import type { ArtShape } from "@/bindings/ArtShape";
import type { BoardRow } from "@/bindings/BoardRow";
import type { FoundArt } from "@/bindings/FoundArt";
import type { RowShape } from "@/bindings/RowShape";
import type { Theme } from "@/bindings/Theme";
import type { ThemedSite } from "@/bindings/ThemedSite";
import type { WishKind } from "@/bindings/WishKind";
import { ChoiceMenu } from "@/components/ChoiceMenu";
import { OfficialMark } from "@/components/OfficialMark";
import { editRow, findThemedArt, setKind, useThemed, wishFor } from "@/themedStore";
import { aboutFound, hasShape, nothingFound, SHAPES, type ShapeFilter } from "@/utils/foundArt";
import { type ChoiceOption, findOption, type Option } from "@/utils/options";
import { COLUMN_GAP, columnsFor, dealOut } from "@/utils/pictureColumns";
import { captionOf, describePicture, type Picture, ratioOf } from "@/utils/pictures";
import { rowName } from "@/utils/themedRows";
import { MenuContent, MenuItem, MenuRoot, MenuTrigger } from "@mtg-art/ui/menu";
import { ScrollArea } from "@mtg-art/ui/scroll-area";
import { Tooltip } from "@mtg-art/ui/tooltip";

/** For a wish whose kind nobody has said. */
const ANY = "any";

const KINDS: Option<WishKind | typeof ANY>[] = [
  { value: ANY, label: "Anything" },
  { value: "character", label: "Character" },
  { value: "creature", label: "Creature" },
  { value: "item", label: "Item" },
  { value: "location", label: "Place" },
  { value: "event", label: "Event" },
];

/** The shapes a card can look for in a deck of `theme`: the deck's own first. */
function rowShapes(theme: Theme): ChoiceOption<RowShape>[] {
  const decks = SHAPES.find(({ value }) => value === (theme.shape ?? "any"));
  return [
    { value: "deck", label: decks?.label ?? "", hint: theme.shape ? "As the deck" : undefined },
    ...SHAPES.filter(({ value }) => value !== (theme.shape ?? "any")),
  ];
}

/** Where to look, in the order they're offered. */
const SITES: Option<ThemedSite>[] = [
  { value: "googleImages", label: "Google Images" },
  { value: "googleImagesBefore", label: "Google Images, before July 2022" },
  { value: "artstation", label: "ArtStation" },
  { value: "deviantart", label: "DeviantArt" },
  { value: "pixiv", label: "Pixiv" },
  { value: "danbooru", label: "Danbooru" },
  { value: "wallhaven", label: "Wallhaven" },
];

/** What of a card's art is being searched for: some to start with, or more than there are. */
export type Searching = "first" | "more";

export interface ThemedArtListProps {
  row: BoardRow;
  at: number;
  theme: Theme;
  /** What to look for, as the user has it. */
  words: string;
  onWords: (words: string) => void;
  searching: Searching | undefined;
  onSearch: (what: Searching) => void;
  /** What was found, of any shape; `undefined` before any are looked for. */
  found: FoundArt[] | undefined;
  /** The only shape it was looked for in. */
  wanted: ArtShape | null;
  /** Those of it to show, and the card's pick. */
  pictures: Picture[];
  shown: Picture | undefined;
  /** The only shape to show of what's found. */
  shape: ShapeFilter;
  onShape: (shape: ShapeFilter) => void;
  onView: (picture: Picture) => void;
}

/** What to look for, for the card that's open, and what was found. */
export function ThemedArtList(props: ThemedArtListProps) {
  const { row, at, words, searching, onSearch, found, pictures, shown, shape, onView } = props;
  const name = rowName(row);

  if (row.face === null || row.idea === "keepOriginal") {
    return (
      <Center as="section" aria-label="Pictures" flex="1" minW="0" p="6">
        <Text fontSize="sm" color="fg.muted" textAlign="center">
          {row.face === null
            ? "Once its card has the right name, its art can be looked for here."
            : "There's nothing to look for."}
        </Text>
      </Center>
    );
  }

  return (
    <Flex as="section" aria-label="Pictures" direction="column" flex="1" minW="0">
      <Search {...props} name={name} />
      {found && found.length > 0 && <Counts found={found} shape={shape} onShape={props.onShape} />}
      {found?.length === 0 && pictures.length > 0 && (
        // Otherwise it's said where the picture would be.
        <Text px="3" pt="2.5" fontSize="sm" color="fg.muted">
          {nothingFound(props.wanted).title}. {nothingFound(props.wanted).next}
        </Text>
      )}
      {pictures.length > 0 ? (
        <Tiles
          key={at}
          at={at}
          name={name}
          pictures={pictures}
          shown={shown}
          found={found}
          onView={onView}
        />
      ) : (
        <Box flex="1" />
      )}
      <HStack gap="2" p="3" borderTopWidth="1px">
        <Tooltip content="Adds pictures the search hasn't shown yet.">
          {/* A disabled button gets no pointer events, so its tooltip hangs on a span. */}
          <Box as="span" display="flex" flex="1">
            <Button
              size="sm"
              variant="outline"
              flex="1"
              disabled={!words.trim() || found === undefined}
              // Not disabled, which would take the focus.
              aria-disabled={searching !== undefined}
              aria-busy={searching === "more"}
              aria-label={`Find more for ${name}`}
              onClick={() => onSearch("more")}
            >
              {searching === "more" ? <Spinner size="inherit" /> : <LuImagePlus />} Find more
            </Button>
          </Box>
        </Tooltip>
        <MenuRoot
          lazyMount
          unmountOnExit
          onSelect={(event) => {
            const site = findOption(SITES, event.value);
            if (site) void findThemedArt(at, words, site);
          }}
        >
          <MenuTrigger asChild>
            <Button
              size="sm"
              variant="outline"
              flex="1"
              disabled={!words.trim()}
              aria-label={`Look on a site for ${name}`}
            >
              <LuExternalLink /> Look on a site
            </Button>
          </MenuTrigger>
          <MenuContent>
            {SITES.map((site) => (
              <MenuItem key={site.value} value={site.value}>
                {site.label}
              </MenuItem>
            ))}
          </MenuContent>
        </MenuRoot>
      </HStack>
    </Flex>
  );
}

/** What to look for, and what kind of thing and shape it should be, which the search goes by. */
function Search({
  row,
  at,
  theme,
  name,
  words,
  onWords,
  searching,
  onSearch,
}: ThemedArtListProps & { name: string }) {
  const kind = wishFor(row, words)?.kind ?? null;
  // One of its own that's the same as the deck's isn't told apart from it.
  const shape = row.shape === (theme.shape ?? "any") ? "deck" : row.shape;
  const names = new Set(row.wishes.flatMap((other) => [other.name, ...other.aliases]));
  const others = [...names].filter((other) => other !== words);
  return (
    <Stack gap="2" p="3" borderBottomWidth="1px">
      <HStack gap="2">
        <Input
          size="sm"
          flex="1"
          minW="0"
          value={words}
          aria-label={`What to look for, for ${name}`}
          placeholder="What should the art show?"
          onChange={(event) => onWords(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") onSearch("first");
          }}
        />
        <Button
          size="sm"
          variant={row.pick ? "outline" : "subtle"}
          disabled={!words.trim()}
          // Not disabled, which would take the focus.
          aria-disabled={searching !== undefined}
          aria-busy={searching === "first"}
          aria-label={`Search for ${name}`}
          onClick={() => onSearch("first")}
        >
          {searching === "first" ? <Spinner size="inherit" /> : <LuSearch />} Search
        </Button>
      </HStack>
      <HStack gap="1.5" flexWrap="wrap">
        <ChoiceMenu
          size="2xs"
          label={`What kind of thing to look for, for ${name}`}
          options={KINDS}
          value={kind ?? ANY}
          disabled={!words.trim()}
          onChange={(chosen) => void setKind(at, words, chosen === ANY ? null : chosen)}
        />
        <ChoiceMenu
          size="2xs"
          label={`Shape to look for, for ${name}`}
          options={rowShapes(theme)}
          value={shape}
          onChange={(chosen) => void editRow(at, { shape: chosen })}
        />
        {others.length > 0 && (
          <Text fontSize="xs" color="fg.muted" ms="1">
            Or:
          </Text>
        )}
        {others.map((other) => (
          <Button key={other} size="2xs" variant="ghost" onClick={() => onWords(other)}>
            {other}
          </Button>
        ))}
      </HStack>
    </Stack>
  );
}

/** How many were found, how many are official, and which of them to show. */
function Counts({
  found,
  shape,
  onShape,
}: {
  found: FoundArt[];
  shape: ShapeFilter;
  onShape: (shape: ShapeFilter) => void;
}) {
  const fitting = found.filter((art) => hasShape(art, shape));
  const official = fitting.filter((art) => art.official).length;
  return (
    <HStack gap="3" px="3" pt="2.5" fontSize="sm">
      <Text color="fg.muted" whiteSpace="nowrap" fontVariantNumeric="tabular-nums">
        {fitting.length < found.length ? `${fitting.length} of ${found.length}` : found.length}{" "}
        found
      </Text>
      {official > 0 && (
        <HStack gap="1" whiteSpace="nowrap">
          <OfficialMark boxSize="4.5" />
          <Text>{official} official</Text>
        </HStack>
      )}
      <ChoiceMenu
        size="2xs"
        ms="auto"
        label="Show"
        showLabel
        options={SHAPES}
        value={shape}
        onChange={onShape}
      />
    </HStack>
  );
}

/** The width of the element the ref is given, in pixels, as it changes: 0 until it's measured. */
function useWidth(): [number, React.RefCallback<HTMLElement>] {
  const [width, setWidth] = useState(0);
  const ref = useCallback((element: HTMLElement) => {
    // At once, for what depends on it to be there from the first time it's painted.
    setWidth(element.clientWidth);
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setWidth(entry.contentRect.width);
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  return [width, ref];
}

/** The pictures, in as many columns as fit, each in its own shape. */
function Tiles({
  at,
  name,
  pictures,
  shown,
  found,
  onView,
}: Pick<ThemedArtListProps, "at" | "pictures" | "shown" | "found" | "onView"> & {
  name: string;
}) {
  const [width, measure] = useWidth();
  const added = useThemed((state) =>
    state.added?.board === state.board?.id && state.added?.row === at ? state.added : null,
  );
  const fresh = new Set(added ? (found ?? []).slice(added.from).map(({ id }) => id) : []);
  const newest = pictures.find(({ found: art }) => art && fresh.has(art.id));
  const viewport = useRef<HTMLDivElement>(null);
  const isMeasured = width > 0;
  const columns = columnsFor(width);
  const shownKey = shown?.key;
  // The arrow keys can go to one that's scrolled away. Only then: not when the pictures are dealt
  // into other columns, with the user looking further down.
  useEffect(() => {
    if (shownKey === undefined || !isMeasured) return;
    viewport.current?.querySelector("[aria-pressed=true]")?.scrollIntoView({ block: "nearest" });
  }, [shownKey, isMeasured]);
  // One that's dealt into another column is made anew, without the focus it had.
  const focused = useRef<Picture["key"] | null>(null);
  const dealt = useRef(columns);
  useLayoutEffect(() => {
    if (dealt.current === columns) return;
    dealt.current = columns;
    if (focused.current === null || document.activeElement !== document.body) return;
    viewport.current
      ?.querySelector<HTMLElement>(`[data-picture="${focused.current}"]`)
      ?.focus({ preventScroll: true });
  }, [columns]);
  useEffect(() => {
    const first = viewport.current?.querySelector("[data-first-added]");
    if (!added || !isMeasured || !viewport.current || !first) return;
    viewport.current.scrollTop +=
      first.getBoundingClientRect().top - viewport.current.getBoundingClientRect().top - COLUMN_GAP;
    // They've been seen, for this card to open at its pick the next time.
    useThemed.setState((state) => (state.added === added ? { added: null } : {}));
  }, [added, isMeasured]);

  return (
    <ScrollArea
      flex="1"
      minH="0"
      label={`Pictures for ${name}`}
      viewportRef={viewport}
      // No wider than the list, for a long name to be cut short rather than the pictures.
      contentProps={{ style: { minWidth: 0 } }}
    >
      <Box p="3">
        <Flex ref={measure} align="start" gap={`${COLUMN_GAP}px`}>
          {(isMeasured ? dealOut(pictures, columns, ratioOf) : []).map((column, place) => (
            <Flex
              // Each is its place: they hold whichever pictures they're dealt.
              key={place}
              direction="column"
              flex="1"
              minW="0"
              gap={`${COLUMN_GAP}px`}
            >
              {column.map((picture) => (
                <Tile
                  key={picture.key}
                  isFirstAdded={picture === newest}
                  picture={picture}
                  isShown={picture === shown}
                  onView={() => onView(picture)}
                  onFocus={() => (focused.current = picture.key)}
                  onBlur={() => (focused.current = null)}
                />
              ))}
            </Flex>
          ))}
        </Flex>
      </Box>
    </ScrollArea>
  );
}

function Tile({
  isFirstAdded,
  picture,
  isShown,
  onView,
  onFocus,
  onBlur,
}: {
  /** Whether it's the first of those that were just added, for the list to go to it. */
  isFirstAdded: boolean;
  picture: Picture;
  isShown: boolean;
  onView: () => void;
  onFocus: () => void;
  onBlur: () => void;
}) {
  const { found, pick } = picture;
  const { from, dpi } = captionOf(picture);
  const isSmall = (found?.print ?? pick?.print)?.quality === "small";
  const src = found
    ? convertFileSrc(found.path)
    : `${convertFileSrc(picture.pick.path)}?${picture.pick.version}`;
  return (
    <Tooltip content={found && aboutFound(found)} disabled={!found}>
      <Button
        data-picture={picture.key}
        data-first-added={isFirstAdded || undefined}
        variant="subtle"
        colorPalette="gray"
        display="block"
        w="full"
        h="auto"
        p="0"
        fontWeight="normal"
        color="fg"
        overflow="hidden"
        // The focus is shown outside of it.
        borderWidth="2px"
        borderColor={isShown ? "emerald.solid" : "transparent"}
        _hover={{
          bg: "colorPalette.muted",
          borderColor: isShown ? "emerald.solid" : "border.emphasized",
        }}
        aria-pressed={isShown}
        aria-label={describePicture(picture)}
        onClick={onView}
        onFocus={onFocus}
        onBlur={onBlur}
      >
        <Image
          src={src}
          alt=""
          w="full"
          objectFit="cover"
          loading="lazy"
          aspectRatio={ratioOf(picture)}
        />
        {pick && (
          <>
            {/* The spaces are for the words not to run together when they're read out. */}
            <Badge
              colorPalette="emerald"
              position="absolute"
              top="1.5"
              insetStart="1.5"
              size="sm"
              variant="solid"
            >
              Picked
            </Badge>{" "}
          </>
        )}
        {found?.official && <OfficialMark position="absolute" top="1" insetEnd="1" boxSize="6" />}
        <HStack as="span" justify="space-between" gap="2" px="2" py="1" fontSize="xs">
          <Text as="span" truncate>
            {from}
          </Text>{" "}
          <Text
            as="span"
            flexShrink="0"
            color={isSmall ? "fg.warning" : "fg.muted"}
            fontVariantNumeric="tabular-nums"
          >
            {dpi}
          </Text>
        </HStack>
      </Button>
    </Tooltip>
  );
}

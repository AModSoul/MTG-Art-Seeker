import {
  Badge,
  Box,
  Button,
  Center,
  Flex,
  Heading,
  HStack,
  IconButton,
  Image,
  Input,
  Spacer,
  Spinner,
  Stack,
  Text,
} from "@chakra-ui/react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { useState } from "react";
import {
  LuArrowLeft,
  LuCheck,
  LuChevronDown,
  LuCopy,
  LuEllipsis,
  LuExternalLink,
  LuFolderOpen,
  LuImage,
  LuImageOff,
  LuImagePlus,
  LuSearch,
  LuSend,
  LuSquare,
} from "react-icons/lu";

import { api } from "@/api";
import type { Board } from "@/bindings/Board";
import type { BoardRow } from "@/bindings/BoardRow";
import type { PickedArt } from "@/bindings/PickedArt";
import type { PrintQuality } from "@/bindings/PrintQuality";
import type { RowShape } from "@/bindings/RowShape";
import type { Theme } from "@/bindings/Theme";
import type { ThemedSite } from "@/bindings/ThemedSite";
import type { WishKind } from "@/bindings/WishKind";
import { FoundPictures } from "@/components/FoundPictures";
import { ThemedOptions } from "@/components/ThemedOptions";
import { showError } from "@/notify";
import { useCardAnvil } from "@/store";
import {
  closeBoard,
  copyCredits,
  correctCard,
  creditRow,
  editRow,
  findThemedArt,
  openBoardPage,
  searchDeck,
  searchRow,
  sendBoard,
  setKind,
  stopSearch,
  useThemed,
  wishFor,
} from "@/themedStore";
import { SHAPES, type ShapeFilter } from "@/utils/foundArt";
import { type ChoiceOption, findOption, type Option } from "@/utils/options";
import { EmptyState } from "@mtg-art/ui/empty-state";
import {
  MenuContent,
  MenuItem,
  MenuRadioItem,
  MenuRadioItemGroup,
  MenuRoot,
  MenuTrigger,
} from "@mtg-art/ui/menu";
import { ScrollArea } from "@mtg-art/ui/scroll-area";
import { SegmentedControl } from "@mtg-art/ui/segmented-control";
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

type Filter = "find" | "picked" | "all";

/** The art picked for a row, unless it keeps Magic's own after all. */
function artOf(row: BoardRow): PickedArt | null {
  return row.idea === "keepOriginal" ? null : row.pick;
}

/** Whether a row still needs art. */
function isWanting(row: BoardRow): boolean {
  return row.pick === null && row.idea !== "keepOriginal";
}

/** A themed deck: a row for each picture it needs, to look for it and see what was picked. */
export function ThemedBoard({ board }: { board: Board }) {
  const [filter, setFilter] = useState<Filter>("all");
  const [shape, setShape] = useState<ShapeFilter>("any");
  const hasFound = useThemed((state) =>
    Object.values(state.found[board.id] ?? {}).some((art) => art.length > 0),
  );
  const sending = useCardAnvil((state) => state.sending > 0);
  const wanting = board.rows.filter(isWanting).length;
  const picked = board.rows.filter((row) => artOf(row) !== null).length;
  const filters: Option<Filter>[] = [
    { value: "all", label: `All ${board.rows.length}` },
    { value: "find", label: `To find ${wanting}` },
    { value: "picked", label: `Picked ${picked}` },
  ];
  // Kept with its place on the board, which is how a row is named to the Rust side. The other
  // faces of a card that was corrected are at the end.
  const rows = board.rows
    .map((row, at) => ({ row, at }))
    .toSorted((a, b) => a.row.card - b.row.card)
    .filter(
      ({ row }) => filter === "all" || (filter === "find" ? isWanting(row) : artOf(row) !== null),
    );

  return (
    <Flex direction="column" h="full">
      <HStack px="5" py="3" gap="2" borderBottomWidth="1px" flexWrap="wrap">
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
        {board.theme.name && <Text color="fg.muted">{board.theme.name}</Text>}
        {board.theme.shape && (
          <Tooltip content="No other shape is looked for, unless a card says so. Change it in the search options.">
            <Badge tabIndex={0}>
              {SHAPES.find(({ value }) => value === board.theme.shape)?.label} art
            </Badge>
          </Tooltip>
        )}
        <ThemedOptions board={board} />
        <Spacer />
        <SegmentedControl
          size="sm"
          aria-label="Which cards to show"
          value={filter}
          items={filters}
          onValueChange={(event) => {
            const chosen = findOption(filters, event.value);
            if (chosen) setFilter(chosen);
          }}
        />
        {hasFound && (
          <ChoiceMenu
            size="sm"
            label="Shape of the pictures to show"
            prefix="Show: "
            options={SHAPES}
            value={shape}
            onChange={setShape}
          />
        )}
        <DeckSearch board={board} />
        <Button
          size="sm"
          variant="outline"
          disabled={picked === 0}
          onClick={() => void copyCredits()}
        >
          <LuCopy /> Copy credits
        </Button>
        <Button
          size="sm"
          disabled={picked === 0}
          loading={sending}
          onClick={() => void sendBoard()}
        >
          <LuSend /> Send to Card Anvil
        </Button>
      </HStack>
      {rows.length === 0 ? (
        <EmptyState
          icon={<LuImage />}
          title={filter === "find" ? "Every card has its art" : "No art picked yet"}
        />
      ) : (
        <ScrollArea flex="1" minH="0">
          <Box as="ul" listStyleType="none">
            {rows.map(({ row, at }) => (
              <ThemedRow key={at} row={row} at={at} theme={board.theme} shape={shape} />
            ))}
          </Box>
        </ScrollArea>
      )}
    </Flex>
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

/** One card: what it's reskinned as, its picked art, and where to look for more. */
function ThemedRow({
  row,
  at,
  theme,
  shape,
}: {
  row: BoardRow;
  at: number;
  theme: Theme;
  shape: ShapeFilter;
}) {
  const card = row.face?.name ?? row.name;
  const name = row.nickname || card;
  const art = artOf(row);
  return (
    <Flex as="li" gap="4" px="5" py="3" borderBottomWidth="1px" align="start">
      <Art art={art} name={name} />
      <Stack gap="1" w={{ base: "44", xl: "72" }} flexShrink="0" minW="0">
        <Text fontWeight="medium">{name}</Text>
        <Text fontSize="sm" color="fg.muted">
          {row.nickname ? card : null}
          {row.quantity > 1 && ` × ${row.quantity}`}
        </Text>
        <HStack gap="2" flexWrap="wrap">
          {row.idea === "undecided" && <Badge>Not decided</Badge>}
          {row.from && (
            <Text fontSize="xs" color="fg.muted">
              {row.from}
            </Text>
          )}
        </HStack>
      </Stack>
      <Stack gap="2" flex="1" minW="0">
        {row.face === null ? (
          <CorrectCard at={at} name={row.name} />
        ) : row.idea === "keepOriginal" ? (
          <Text fontSize="sm" color="fg.muted">
            Keeps Magic's own art.
          </Text>
        ) : (
          <Search row={row} at={at} name={name} theme={theme} />
        )}
        {art && <Picked key={art.version} pick={art} at={at} name={name} />}
        {row.face && row.idea !== "keepOriginal" && (
          <FoundPictures
            at={at}
            name={name}
            hasArt={art !== null}

            shape={shape}
          />
        )}
        {row.notes && (
          <Text fontSize="sm" color="fg.muted" lineClamp={3} whiteSpace="pre-line">
            {row.notes}
          </Text>
        )}
      </Stack>
      <RowMenu row={row} at={at} name={name} />
    </Flex>
  );
}

function Art({ art, name }: { art: PickedArt | null; name: string }) {
  return (
    <Center w="36" h="24" flexShrink="0" rounded="md" overflow="hidden" bg="bg.subtle">
      {art ? (
        <Image
          // A new pick can take the last one's path, which would show the last one still.
          src={`${convertFileSrc(art.path)}?${art.version}`}
          alt={`The art picked for ${name}`}
          w="full"
          h="full"
          objectFit="cover"
          loading="lazy"
        />
      ) : (
        <Box color="fg.subtle" aria-hidden>
          <LuImageOff />
        </Box>
      )}
    </Center>
  );
}

/** For a name no card has: the right one, to type in. */
function CorrectCard({ at, name }: { at: number; name: string }) {
  const [right, setRight] = useState(name);
  const [saving, setSaving] = useState(false);
  const canSave = right.trim() !== "" && right.trim() !== name;

  async function save() {
    if (!canSave) return;
    setSaving(true);
    await correctCard(at, right);
    setSaving(false);
  }

  return (
    <Stack gap="1">
      <Text fontSize="sm" color="fg.warning">
        No card has this name. What should it be?
      </Text>
      <HStack gap="2">
        <Input
          size="sm"
          maxW="md"
          value={right}
          aria-label={`The right name for ${name}`}
          onChange={(event) => setRight(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") void save();
          }}
        />
        <Button
          size="sm"
          variant="subtle"
          disabled={!canSave}
          loading={saving}
          onClick={() => void save()}
        >
          <LuCheck /> Correct it
        </Button>
      </HStack>
    </Stack>
  );
}

/** What to look for, starting from the row's first wish, and where. */
function Search({
  row,
  at,
  name,
  theme,
}: {
  row: BoardRow;
  at: number;
  name: string;
  theme: Theme;
}) {
  const [wish, setWish] = useState(row.wishes[0]?.name ?? "");
  const [searching, setSearching] = useState<"first" | "more" | null>(null);
  const hasSearched = useThemed(
    (state) => state.board !== null && state.found[state.board.id]?.[at] !== undefined,
  );

  async function search(what: "first" | "more") {
    if (!wish.trim() || searching) return;
    setSearching(what);
    await searchRow(at, wish, what === "more");
    setSearching(null);
  }

  const kind = wishFor(row, wish)?.kind ?? null;
  // One of its own that's the same as the deck's isn't told apart from it.
  const shape = row.shape === (theme.shape ?? "any") ? "deck" : row.shape;
  const names = new Set(row.wishes.flatMap((other) => [other.name, ...other.aliases]));
  const others = [...names].filter((other) => other !== wish);
  return (
    <Stack gap="1">
      <HStack gap="2" flexWrap="wrap">
        <Input
          size="sm"
          flex="1"
          minW="40"
          maxW="md"
          value={wish}
          aria-label={`What to look for, for ${name}`}
          placeholder="What should the art show?"
          onChange={(event) => setWish(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") void search("first");
          }}
        />
        <Button
          size="sm"
          variant={row.pick ? "outline" : "subtle"}
          disabled={!wish.trim()}
          // Not disabled, which would take the focus.
          aria-disabled={searching !== null}
          aria-busy={searching === "first"}
          aria-label={`Search for ${name}`}
          onClick={() => void search("first")}
        >
          {searching === "first" ? <Spinner size="inherit" /> : <LuSearch />} Search
        </Button>
        <Tooltip content="Adds pictures the search hasn't shown yet.">
          <Button
            size="sm"
            variant="outline"
            disabled={!wish.trim() || !hasSearched}
            aria-disabled={searching !== null}
            aria-busy={searching === "more"}
            aria-label={`Find more for ${name}`}
            onClick={() => void search("more")}
          >
            {searching === "more" ? <Spinner size="inherit" /> : <LuImagePlus />} Find more
          </Button>
        </Tooltip>
        {/* Only mounted while open: a deck has a hundred of these. */}
        <MenuRoot
          lazyMount
          unmountOnExit
          onSelect={(event) => {
            const site = findOption(SITES, event.value);
            if (site) void findThemedArt(at, wish, site);
          }}
        >
          <MenuTrigger asChild>
            <Button
              size="sm"
              variant="ghost"
              disabled={!wish.trim()}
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
      <HStack gap="1" flexWrap="wrap">
        {/* What kind of thing the art should show, which the search goes by. */}
        <ChoiceMenu
          size="2xs"
          label={`What kind of thing to look for, for ${name}`}
          options={KINDS}
          value={kind ?? ANY}
          disabled={!wish.trim()}
          onChange={(chosen) => void setKind(at, wish, chosen === ANY ? null : chosen)}
        />
        <ChoiceMenu
          size="2xs"
          label={`Shape to look for, for ${name}`}
          options={rowShapes(theme)}
          value={shape}
          onChange={(chosen) => void editRow(at, { shape: chosen })}
        />
        {others.length > 0 && (
          <Text fontSize="xs" color="fg.muted" ms="2">
            Or:
          </Text>
        )}
        {others.map((other) => (
          <Button key={other} size="2xs" variant="ghost" onClick={() => setWish(other)}>
            {other}
          </Button>
        ))}
      </HStack>
    </Stack>
  );
}

/** A small menu to choose one of a few things from, whose button says which it is. */
function ChoiceMenu<T extends string>({
  size,
  label,
  prefix,
  options,
  value,
  disabled,
  onChange,
}: {
  size: "2xs" | "sm";
  label: string;
  /** What comes before the choice on the button. */
  prefix?: string;
  options: readonly ChoiceOption<T>[];
  value: T;
  disabled?: boolean;
  onChange: (value: T) => void;
}) {
  const chosen = options.find((option) => option.value === value)?.label;
  return (
    <MenuRoot lazyMount unmountOnExit>
      <MenuTrigger asChild>
        <Button
          size={size}
          variant="outline"
          disabled={disabled}
          aria-label={`${label}: ${chosen}`}
        >
          {prefix}
          {chosen} <LuChevronDown />
        </Button>
      </MenuTrigger>
      <MenuContent>
        <MenuRadioItemGroup
          value={value}
          onValueChange={(event) => {
            const picked = findOption(options, event.value);
            if (picked) onChange(picked);
          }}
        >
          {options.map((option) => (
            <MenuRadioItem key={option.value} value={option.value}>
              {option.label}
              {option.hint && (
                <Text as="span" display="block" fontSize="xs" color="fg.muted">
                  {option.hint}
                </Text>
              )}
            </MenuRadioItem>
          ))}
        </MenuRadioItemGroup>
      </MenuContent>
    </MenuRoot>
  );
}

const QUALITY: Record<PrintQuality, { palette: string; label: string; tip: string }> = {
  good: {
    palette: "green",
    label: "Prints well",
    tip: "Sharp in a normal card's art box.",
  },
  usable: {
    palette: "yellow",
    label: "Usable",
    tip: "A little soft in a normal card's art box. A larger copy would print better.",
  },
  small: {
    palette: "orange",
    label: "Small",
    tip: "Blurry in a normal card's art box. Look for a larger copy, or enlarge it.",
  },
};

/** The picked art's artist, to correct, and how it would print. */
function Picked({ pick, at, name }: { pick: PickedArt; at: number; name: string }) {
  const [artist, setArtist] = useState(pick.artist);
  const quality = pick.print && QUALITY[pick.print.quality];

  function save() {
    if (artist.trim() !== pick.artist) creditRow(at, artist);
  }

  return (
    <HStack gap="2" flexWrap="wrap">
      <Input
        size="sm"
        maxW="56"
        value={artist}
        aria-label={`Who made the art for ${name}`}
        placeholder="Artist not known"
        onChange={(event) => setArtist(event.target.value)}
        onBlur={save}
        onKeyDown={(event) => {
          if (event.key === "Enter") save();
        }}
      />
      {pick.size && (
        <Text fontSize="sm" color="fg.muted" fontVariantNumeric="tabular-nums">
          {pick.size.width} × {pick.size.height}
        </Text>
      )}
      {pick.print && quality && (
        <Tooltip content={quality.tip}>
          <Badge colorPalette={quality.palette} variant="subtle" tabIndex={0}>
            {quality.label}, {pick.print.dpi} DPI
          </Badge>
        </Tooltip>
      )}
      {!pick.page && (
        <Text fontSize="sm" color="fg.muted">
          Its page isn't known
        </Text>
      )}
    </HStack>
  );
}

async function reveal(path: string) {
  try {
    await api.revealFile(path);
  } catch (error) {
    showError("Couldn't show the file", error);
  }
}

/** What else can be done with a row. */
function RowMenu({ row, at, name }: { row: BoardRow; at: number; name: string }) {
  const pick = artOf(row);
  const keepsOriginal = row.idea === "keepOriginal";

  return (
    <MenuRoot lazyMount unmountOnExit>
      <MenuTrigger asChild>
        <IconButton size="sm" variant="ghost" aria-label={`More for ${name}`}>
          <LuEllipsis />
        </IconButton>
      </MenuTrigger>
      <MenuContent>
        {pick && (
          <MenuItem value="reveal" onClick={() => void reveal(pick.path)}>
            <LuFolderOpen /> Show in its folder
          </MenuItem>
        )}
        {pick?.page && (
          <MenuItem value="page" onClick={() => void openBoardPage(at)}>
            <LuExternalLink /> Open the page it's from
          </MenuItem>
        )}
        <MenuItem
          value="original"
          onClick={() => void editRow(at, { idea: keepsOriginal ? "undecided" : "keepOriginal" })}
        >
          <LuImage /> {keepsOriginal ? "Find other art for it" : "Keep Magic's own art"}
        </MenuItem>
      </MenuContent>
    </MenuRoot>
  );
}

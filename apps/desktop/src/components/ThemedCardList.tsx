import {
  Box,
  Button,
  Center,
  Flex,
  HStack,
  Icon,
  Image,
  Spinner,
  Stack,
  Text,
  VStack,
} from "@chakra-ui/react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { useState } from "react";
import { LuChevronRight, LuImage, LuImageOff } from "react-icons/lu";

import type { Board } from "@/bindings/Board";
import type { BoardRow } from "@/bindings/BoardRow";
import { ChoiceMenu } from "@/components/ChoiceMenu";
import { useThemed, useThemedLayout } from "@/themedStore";
import { findOption, type Option } from "@/utils/options";
import {
  artOf,
  cardName,
  groupRows,
  isWanting,
  type PlacedRow,
  ROW_SORTS,
  rowName,
  sortRows,
} from "@/utils/themedRows";
import { EmptyState } from "@mtg-art/ui/empty-state";
import { ScrollArea } from "@mtg-art/ui/scroll-area";
import { SegmentedControl } from "@mtg-art/ui/segmented-control";

type Filter = "find" | "picked" | "all";

const MODES: Option<"list" | "groups">[] = [
  { value: "list", label: "List" },
  { value: "groups", label: "Groups" },
];

/** A deck's cards, to choose the one that's open: in one list, or grouped by what they show. */
export function ThemedCardList({
  board,
  open,
  isSearching,
  onOpen,
}: {
  board: Board;
  /** The place on the board of the card that's open. */
  open: number;
  /** Whether the card at a place is being searched for on its own. */
  isSearching: (at: number) => boolean;
  onOpen: (at: number) => void;
}) {
  const { mode, sort: kept } = useThemedLayout();
  // It may be one that another version of the app has.
  const sort = findOption(ROW_SORTS, kept) ?? "deck";
  const [filter, setFilter] = useState<Filter>("all");
  const [shut, setShut] = useState<ReadonlySet<string>>(new Set());

  const wanting = board.rows.filter(isWanting).length;
  const picked = board.rows.filter((row) => artOf(row) !== null).length;
  const filters: Option<Filter>[] = [
    { value: "all", label: `All ${board.rows.length}` },
    { value: "find", label: `To find ${wanting}` },
    { value: "picked", label: `Picked ${picked}` },
  ];
  const rows = sortRows(
    board.rows
      .map((row, at) => ({ row, at }))
      .filter(
        ({ row }) => filter === "all" || (filter === "find" ? isWanting(row) : artOf(row) !== null),
      ),
    sort,
  );

  // The first card there is, if the open one isn't shown: Tab has to reach one of them.
  const groups = mode === "groups" ? groupRows(rows) : [{ label: "", rows }];
  const shown = groups.flatMap((group) => (shut.has(group.label) ? [] : group.rows));
  const reached = shown.some(({ at }) => at === open) ? open : shown[0]?.at;

  function toggle(label: string) {
    const next = new Set(shut);
    if (!next.delete(label)) next.add(label);
    setShut(next);
  }

  const cards = (placed: PlacedRow[]) => (
    <Box as="ul" listStyleType="none" p="1.5">
      {placed.map(({ row, at }) => (
        <Card
          key={at}
          row={row}
          at={at}
          boardId={board.id}
          open={at === open}
          reached={at === reached}
          searching={isSearching(at)}
          onOpen={() => onOpen(at)}
        />
      ))}
    </Box>
  );

  return (
    <Flex
      as="nav"
      aria-label="Cards"
      direction="column"
      w={{ base: "64", xl: "80" }}
      flexShrink="0"
      borderEndWidth="1px"
    >
      <Stack gap="2" p="3" borderBottomWidth="1px" align="start">
        <SegmentedControl
          size="xs"
          aria-label="Which cards to show"
          value={filter}
          items={filters}
          onValueChange={(event) => {
            const chosen = findOption(filters, event.value);
            if (chosen) setFilter(chosen);
          }}
        />
        <HStack gap="2" w="full">
          <ChoiceMenu
            size="xs"
            flex="1"
            minW="0"
            justifyContent="space-between"
            label="Sort"
            showLabel
            options={ROW_SORTS}
            value={sort}
            onChange={(chosen) => useThemedLayout.setState({ sort: chosen })}
          />
          <SegmentedControl
            size="xs"
            aria-label="How to show the cards"
            value={mode}
            items={MODES}
            onValueChange={(event) => {
              const chosen = findOption(MODES, event.value);
              if (chosen) useThemedLayout.setState({ mode: chosen });
            }}
          />
        </HStack>
      </Stack>
      {rows.length === 0 ? (
        <EmptyState
          size="sm"
          icon={<LuImage />}
          title={filter === "find" ? "Every card has its art" : "No art picked yet"}
        />
      ) : (
        <ScrollArea
          flex="1"
          minH="0"
          // No wider than the list, for long names to be cut short rather than what's after them.
          contentProps={{ style: { minWidth: 0 } }}
        >
          <Box key={`${mode} ${sort} ${filter}`} ref={showOpen} onKeyDown={moveFocus}>
            {mode === "list"
              ? cards(rows)
              : groups.map((group) => (
                  <Group
                    key={group.label}
                    label={group.label}
                    rows={group.rows}
                    open={!shut.has(group.label)}
                    onToggle={() => toggle(group.label)}
                  >
                    {cards(group.rows)}
                  </Group>
                ))}
          </Box>
        </ScrollArea>
      )}
    </Flex>
  );
}

/** Brings the open card into view in a list that has just been made or put in another order: it can
 * be far down. */
function showOpen(list: HTMLElement | null) {
  list?.querySelector("[aria-current]")?.scrollIntoView({ block: "nearest" });
}

/** Goes from card to card, or group, by the arrow keys. Tab stops only at the open card, rather
 * than at each of a hundred. */
function moveFocus(event: React.KeyboardEvent<HTMLElement>) {
  const by = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
  if (by === 0) return;
  const buttons = [...event.currentTarget.querySelectorAll("button")];
  const now = buttons.findIndex((button) => button === document.activeElement);
  const next = now === -1 ? undefined : buttons[now + by];
  // Even at the ends, where the list would scroll away from it.
  event.preventDefault();
  next?.focus();
}

/** The cards of one category, which can be put away. */
function Group({
  label,
  rows,
  open,
  onToggle,
  children,
}: {
  label: string;
  rows: PlacedRow[];
  open: boolean;
  onToggle: () => void;
  children: React.ReactNode;
}) {
  const wanting = rows.filter(({ row }) => isWanting(row)).length;
  return (
    <Box as="section" aria-label={label}>
      <Button
        variant="subtle"
        colorPalette="gray"
        size="sm"
        w="full"
        px="3"
        justifyContent="start"
        rounded="none"
        // Over the cards that scroll under it.
        position="sticky"
        top="0"
        zIndex="docked"
        focusRing="inside"
        aria-expanded={open}
        onClick={onToggle}
      >
        <Icon
          color="fg.muted"
          transition="transform"
          transform={open ? "rotate(90deg)" : undefined}
          aria-hidden
        >
          <LuChevronRight />
        </Icon>
        <Text as="span" fontWeight="semibold">
          {label}
        </Text>
        <Text as="span" color="fg.muted" flex="1" textAlign="start">
          {rows.length}
        </Text>
        <Text as="span" fontSize="xs" color={wanting > 0 ? "fg.warning" : "emerald.fg"}>
          {wanting > 0 ? `${wanting} to find` : "All done"}
        </Text>
      </Button>
      {open && children}
    </Box>
  );
}

interface Status {
  label: string;
  color: string;
  dot: string;
}

/** How far along a card is, given how many pictures were found for it: `undefined` if none were
 * looked for. */
function statusOf(row: BoardRow, found: number | undefined): Status {
  if (row.idea === "keepOriginal") {
    return { label: "Own art", color: "fg.muted", dot: "border.emphasized" };
  }
  if (row.pick) return { label: "Picked", color: "emerald.fg", dot: "green.solid" };
  if (row.face === null) return { label: "Wrong name", color: "fg.error", dot: "red.solid" };
  if (found) return { label: `${found} found`, color: "fg.warning", dot: "orange.solid" };
  return {
    label: found === 0 ? "None found" : "None yet",
    color: "fg.muted",
    dot: "border.emphasized",
  };
}

function Card({
  row,
  at,
  boardId,
  open,
  reached,
  searching,
  onOpen,
}: {
  row: BoardRow;
  at: number;
  boardId: string;
  open: boolean;
  /** Whether it's the one Tab stops at. */
  reached: boolean;
  searching: boolean;
  onOpen: () => void;
}) {
  const found = useThemed((state) => state.found[boardId]?.[at]);
  const art = artOf(row);
  // What there is to choose from, dimmed until it's chosen.
  const first = isWanting(row) ? found?.[0] : undefined;
  // A new pick can take the last one's path, which would show the last one still.
  const src = art
    ? `${convertFileSrc(art.path)}?${art.version}`
    : first && convertFileSrc(first.path);
  const status = statusOf(row, found?.length);
  return (
    <Box as="li">
      <Button
        variant={open ? "subtle" : "ghost"}
        w="full"
        h="auto"
        p="1.5"
        pe="2.5"
        gap="3"
        justifyContent="start"
        textAlign="start"
        fontWeight="normal"
        color="fg"
        _hover={open ? { bg: "colorPalette.subtle" } : undefined}
        focusRing="inside"
        // Clear of a group's heading, which stays at the top.
        scrollMarginTop="10"
        tabIndex={reached ? 0 : -1}
        aria-current={open ? "true" : undefined}
        onClick={onOpen}
      >
        <Center w="16" h="11" flexShrink="0" rounded="sm" overflow="hidden" bg="bg.subtle">
          {src ? (
            <Image
              src={src}
              alt=""
              w="full"
              h="full"
              objectFit="cover"
              opacity={art ? 1 : 0.45}
              loading="lazy"
            />
          ) : (
            <Box color="fg.subtle" aria-hidden>
              <LuImageOff />
            </Box>
          )}
        </Center>
        <VStack gap="0" flex="1" minW="0" align="stretch">
          <Text as="span" fontSize="sm" fontWeight="medium" truncate>
            {rowName(row)}
          </Text>
          <Text as="span" fontSize="xs" color={open ? "emerald.fg" : "fg.muted"} truncate>
            {row.nickname ? cardName(row) : null}
            {row.quantity > 1 && ` × ${row.quantity}`}
          </Text>
        </VStack>
        <HStack as="span" gap="1.5" fontSize="xs" flexShrink="0" color={open ? "fg" : status.color}>
          {searching ? (
            <Spinner size="xs" aria-label="Searching" />
          ) : (
            <Box as="span" w="1.5" h="1.5" rounded="full" bg={status.dot} />
          )}
          {status.label}
        </HStack>
      </Button>
    </Box>
  );
}

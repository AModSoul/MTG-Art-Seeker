import {
  Badge,
  Box,
  Button,
  Center,
  Flex,
  Heading,
  HStack,
  IconButton,
  type IconButtonProps,
  Image,
  Input,
  Spinner,
  Stack,
  Text,
  VisuallyHidden,
} from "@chakra-ui/react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import {
  LuCheck,
  LuChevronLeft,
  LuChevronRight,
  LuEllipsis,
  LuExternalLink,
  LuFolderOpen,
  LuImage,
} from "react-icons/lu";

import { api } from "@/api";
import type { ArtShape } from "@/bindings/ArtShape";
import type { BoardRow } from "@/bindings/BoardRow";
import type { FoundArt } from "@/bindings/FoundArt";
import type { PickedArt } from "@/bindings/PickedArt";
import { OfficialMark } from "@/components/OfficialMark";
import { PrintBadge } from "@/components/PrintBadge";
import { showError } from "@/notify";
import { creditRow, editRow, openBoardPage, openFound, useThemed, viewFound } from "@/themedStore";
import { aboutFound, FOUND_SITES, nothingFound, type ShapeFilter } from "@/utils/foundArt";
import type { Picture } from "@/utils/pictures";
import { artOf, cardName, rowName } from "@/utils/themedRows";
import { Alert } from "@mtg-art/ui/alert";
import { EmptyState } from "@mtg-art/ui/empty-state";
import { MenuContent, MenuItem, MenuRoot, MenuTrigger } from "@mtg-art/ui/menu";
import { Tooltip } from "@mtg-art/ui/tooltip";

export interface ThemedPreviewProps {
  row: BoardRow;
  at: number;
  /** The picture that's shown, if there's any. */
  shown: Picture | undefined;
  /** Its place among those there are to go through, from 0, and how many those are. */
  place: number;
  count: number;
  /** How many were found, of any shape; `undefined` before any are looked for. */
  found: number | undefined;
  /** The only shape they were looked for in. */
  wanted: ArtShape | null;
  /** The only shape that's shown of them. */
  shape: ShapeFilter;
  searching: boolean;
  /** Whether one of them is being saved as the card's art. */
  saving: boolean;
  /** The right name for one that no card has, as the user has it. */
  rightName: string;
  correcting: boolean;
  onStep: (by: 1 | -1) => void;
  onPick: (id: number) => void;
  onShowEveryShape: () => void;
  onRightName: (name: string) => void;
  onCorrect: (name: string) => void;
}

/** The card that's open, and one of its pictures, large. The others are an arrow away. */
export function ThemedPreview(props: ThemedPreviewProps) {
  const { row, at, shown, place, count, onStep } = props;
  const name = rowName(row);
  return (
    <Flex as="section" aria-label={name} direction="column" flex="1" minW="0">
      <HStack gap="3" px="4" py="2.5" align="start">
        <Box flex="1" minW="0">
          <HStack gap="2">
            <Heading as="h3" size="md" truncate>
              {name}
            </Heading>
            {row.idea === "undecided" && <Badge flexShrink="0">Not decided</Badge>}
          </HStack>
          <Text fontSize="sm" color="fg.muted" truncate>
            {[
              (row.nickname ? cardName(row) : "") + (row.quantity > 1 ? ` × ${row.quantity}` : ""),
              row.from,
            ]
              .filter(Boolean)
              .join(" · ")}
          </Text>
          {row.notes && (
            <Tooltip content={row.notes} contentProps={{ whiteSpace: "pre-line" }}>
              <Text fontSize="sm" color="fg.muted" lineClamp={2}>
                {row.notes}
              </Text>
            </Tooltip>
          )}
        </Box>
        {count > 1 && (
          <Text
            fontSize="sm"
            lineHeight="2rem"
            color="fg.muted"
            whiteSpace="nowrap"
            fontVariantNumeric="tabular-nums"
          >
            Picture {place + 1} of {count}
          </Text>
        )}
        <RowMenu row={row} at={at} name={name} />
      </HStack>
      {shown ? (
        <>
          <Center position="relative" flex="1" minH="0" bg="bg.subtle">
            {shown.pick ? (
              <Image
                // A new pick can take the last one's path, which would show the last one still.
                src={`${convertFileSrc(shown.pick.path)}?${shown.pick.version}`}
                alt={`The art picked for ${name}`}
                position="absolute"
                inset="0"
                w="full"
                h="full"
                objectFit="contain"
              />
            ) : (
              <Large key={`${at} ${shown.key}`} art={shown.found} at={at} name={name} />
            )}
            {count > 1 && (
              <>
                <Arrow label="Previous picture" insetStart="3" onClick={() => onStep(-1)}>
                  <LuChevronLeft />
                </Arrow>
                <Arrow label="Next picture" insetEnd="3" onClick={() => onStep(1)}>
                  <LuChevronRight />
                </Arrow>
              </>
            )}
          </Center>
          <Details {...props} shown={shown} name={name} />
        </>
      ) : (
        <Center flex="1" minH="0" p="4" bg="bg.subtle">
          <NoPicture {...props} />
        </Center>
      )}
    </Flex>
  );
}

/** Goes to another picture, from over the one that's shown. */
function Arrow({ label, ...props }: Omit<IconButtonProps, "aria-label"> & { label: string }) {
  return (
    <Tooltip content={label}>
      <IconButton
        variant="outline"
        rounded="full"
        position="absolute"
        top="50%"
        transform="translateY(-50%)"
        bg="bg/85"
        _hover={{ bg: "bg.muted" }}
        aria-label={label}
        {...props}
      />
    </Tooltip>
  );
}

/** One that was found: the small picture, until the whole of it is there. */
function Large({ art, at, name }: { art: FoundArt; at: number; name: string }) {
  const full = useThemed((state) => state.full[art.id]);

  useEffect(() => {
    void viewFound(at, art.id);
  }, [at, art.id]);

  return (
    <>
      <Image
        src={convertFileSrc(full?.path ?? art.path)}
        alt={`${art.title || "A picture"} from ${FOUND_SITES[art.site]}, for ${name}`}
        position="absolute"
        inset="0"
        w="full"
        h="full"
        objectFit="contain"
      />
      {full === undefined && (
        <Center position="absolute" bottom="3" insetEnd="3" p="2" rounded="full" bg="bg/80">
          <Spinner size="sm" />
          <VisuallyHidden as="output">Loading the whole picture</VisuallyHidden>
        </Center>
      )}
      {full === null && (
        <Alert
          status="warning"
          size="sm"
          position="absolute"
          bottom="3"
          insetX="3"
          w="auto"
          title="The whole picture couldn't be loaded, so this is the small one. Its page may still have it."
        />
      )}
    </>
  );
}

/** What's known of the picture that's shown, and what to do with it. */
function Details({
  at,
  shown,
  name,
  saving,
  onPick,
}: ThemedPreviewProps & { shown: Picture; name: string }) {
  const { found, pick } = shown;
  const full = useThemed((state) => (found ? state.full[found.id] : undefined));
  // As it was measured, whatever its site said.
  const { size, print } = pick ? pick : (full ?? found);
  // One that was found opens in the finder window, where a larger copy can be saved. That of an
  // earlier pick opens in the browser.
  const page = found
    ? found.hasPage && (() => openFound(at, found.id))
    : pick.page !== null && (() => openBoardPage(at));

  return (
    <Flex gap="3" px="4" py="3" align="center" flexWrap="wrap" borderTopWidth="1px">
      <Stack gap="1" flex="999 1 16rem" minW="0">
        <HStack gap="2" flexWrap="wrap" fontSize="sm">
          {found && <Text fontWeight="medium">{FOUND_SITES[found.site]}</Text>}
          {size && (
            <Text color="fg.muted" fontVariantNumeric="tabular-nums">
              {size.width} × {size.height}
            </Text>
          )}
          {print && <PrintBadge print={print} />}
          {found?.official && (
            <HStack gap="1">
              <OfficialMark boxSize="5" />
              <Text>Official</Text>
            </HStack>
          )}
          {pick && !pick.page && <Text color="fg.muted">Its page isn't known</Text>}
        </HStack>
        {pick ? (
          <Artist key={`${at} ${pick.version}`} pick={pick} at={at} name={name} />
        ) : (
          <Tooltip content={aboutFound(found)}>
            <Text fontSize="sm" color="fg.muted" lineClamp={2}>
              {aboutFound(found)}
            </Text>
          </Tooltip>
        )}
      </Stack>
      <HStack gap="2" flex="1 0 auto">
        {page && (
          <Button size="sm" variant="outline" onClick={() => void page()}>
            <LuExternalLink /> Open its page
          </Button>
        )}
        <Button
          size="sm"
          flex="1"
          // As wide either way, for the picture not to move when it's picked.
          minW="10.5rem"
          variant={pick ? "subtle" : "solid"}
          // Not disabled, which would take the focus, and with it the arrow keys.
          aria-disabled={saving || pick !== null}
          aria-busy={saving}
          _disabled={pick ? { opacity: 1, cursor: "default" } : undefined}
          aria-label={pick ? `Picked for ${name}` : `Use this picture for ${name}`}
          onClick={() => {
            if (!pick && !saving) onPick(found.id);
          }}
        >
          {saving ? <Spinner size="inherit" /> : <LuCheck />}
          {pick ? "Picked" : "Use this picture"}
        </Button>
      </HStack>
    </Flex>
  );
}

/** Who made the picked art, to correct. */
function Artist({ pick, at, name }: { pick: PickedArt; at: number; name: string }) {
  const [artist, setArtist] = useState(pick.artist);
  // One that was typed before a look at another picture may only be saved now.
  const [saved, setSaved] = useState(pick.artist);
  if (saved !== pick.artist) {
    setSaved(pick.artist);
    if (artist === saved) setArtist(pick.artist);
  }

  function save() {
    if (artist.trim() !== pick.artist) creditRow(at, artist);
  }

  return (
    <Input
      size="sm"
      maxW="64"
      value={artist}
      aria-label={`Who made the art for ${name}`}
      placeholder="Artist not known"
      onChange={(event) => setArtist(event.target.value)}
      onBlur={save}
      onKeyDown={(event) => {
        if (event.key === "Enter") save();
      }}
    />
  );
}

/** Why there's no picture, and what to do about it. */
function NoPicture(props: ThemedPreviewProps) {
  const { row, at, found, wanted, shape, searching, onShowEveryShape } = props;
  if (row.face === null) return <CorrectCard {...props} />;
  if (row.idea === "keepOriginal") {
    return (
      <EmptyState icon={<LuImage />} title="Keeps Magic's own art">
        <Button size="sm" variant="outline" onClick={() => void editRow(at, { idea: "undecided" })}>
          Find other art for it
        </Button>
      </EmptyState>
    );
  }
  if (searching) {
    return (
      <HStack as="output" color="fg.muted">
        <Spinner size="sm" /> Searching…
      </HStack>
    );
  }
  if (found) {
    return (
      <EmptyState
        icon={<LuImage />}
        title={
          found === 1 ? `The one found isn't ${shape}` : `None of the ${found} found are ${shape}`
        }
      >
        <Button size="sm" variant="outline" onClick={onShowEveryShape}>
          Show every shape
        </Button>
      </EmptyState>
    );
  }
  if (found === 0) {
    const { title, next } = nothingFound(wanted);
    return <EmptyState icon={<LuImage />} title={title} description={next} />;
  }
  return (
    <EmptyState
      icon={<LuImage />}
      title="No pictures yet"
      description="Search for some, or look on a site."
    />
  );
}

/** For a name no card has: the right one, to type in. */
function CorrectCard({ row, rightName, correcting, onRightName, onCorrect }: ThemedPreviewProps) {
  const canSave = rightName.trim() !== "" && rightName.trim() !== row.name && !correcting;

  return (
    <Stack gap="2" w="full" maxW="sm">
      <Text fontSize="sm" color="fg.warning">
        No card has this name. What should it be?
      </Text>
      <HStack gap="2">
        <Input
          size="sm"
          value={rightName}
          aria-label={`The right name for ${row.name}`}
          onChange={(event) => onRightName(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && canSave) onCorrect(rightName);
          }}
        />
        <Button
          size="sm"
          variant="subtle"
          disabled={!canSave}
          loading={correcting}
          onClick={() => onCorrect(rightName)}
        >
          <LuCheck /> Correct it
        </Button>
      </HStack>
    </Stack>
  );
}

async function reveal(path: string) {
  try {
    await api.revealFile(path);
  } catch (error) {
    showError("Couldn't show the file", error);
  }
}

/** What else can be done with a card. */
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

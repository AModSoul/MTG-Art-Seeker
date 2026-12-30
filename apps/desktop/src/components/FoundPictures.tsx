import {
  Badge,
  Box,
  Button,
  Center,
  chakra,
  HStack,
  IconButton,
  Image,
  Spinner,
  Stack,
  Text,
} from "@chakra-ui/react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { useRef, useState } from "react";
import { LuChevronDown, LuChevronUp, LuExternalLink, LuZoomIn } from "react-icons/lu";

import type { FoundArt } from "@/bindings/FoundArt";
import { FoundPreview } from "@/components/FoundPreview";
import { openFound, pickFound, useThemed, viewFound } from "@/themedStore";
import { aboutFound, FOUND_SITES } from "@/utils/foundArt";
import { ScrollArea } from "@mtg-art/ui/scroll-area";
import { Tooltip } from "@mtg-art/ui/tooltip";

/** The pictures found for a row, to choose its art from. Once it has some, the others are a
 * click away. */
export function FoundPictures({ at, name, hasArt }: { at: number; name: string; hasArt: boolean }) {
  const found = useThemed((state) => state.board && state.found[state.board.id]?.[at]);
  const [open, setOpen] = useState(false);
  // The one being downloaded.
  const [saving, setSaving] = useState<number | null>(null);
  // The one being looked at large.
  const [viewing, setViewing] = useState<number | null>(null);
  // What opened it, and what's left to go back to once a picture is chosen and the rest are
  // put away.
  const opener = useRef<HTMLElement | null>(null);
  const toggle = useRef<HTMLButtonElement | null>(null);
  if (!found) return null;
  if (found.length === 0) {
    return (
      <Text fontSize="sm" color="fg.muted">
        Nothing found. Try other words, or look on a site.
      </Text>
    );
  }

  async function pick(id: number) {
    setSaving(id);
    const saved = await pickFound(at, id);
    setSaving(null);
    // Otherwise the others are still there to choose from.
    if (saved) {
      setOpen(false);
      setViewing(null);
    }
  }

  function view(id: number | null) {
    setViewing(id);
    if (id !== null) void viewFound(at, id);
  }

  const isOpen = open || !hasArt;
  return (
    <Stack gap="2">
      {hasArt && (
        <Button
          ref={toggle}
          size="xs"
          variant="ghost"
          alignSelf="start"
          aria-expanded={isOpen}
          aria-label={isOpen ? `Hide pictures for ${name}` : `Other pictures for ${name}`}
          onClick={() => setOpen(!open)}
        >
          {isOpen ? <LuChevronUp /> : <LuChevronDown />}
          {isOpen ? "Hide pictures" : `Other pictures (${found.length})`}
        </Button>
      )}
      {isOpen && (
        // As wide as the row, however many there are: it's they that scroll, not the board.
        <ScrollArea orientation="horizontal" label={`Pictures found for ${name}`} w="0" minW="full">
          <HStack gap="3" align="start" pb="3">
            {found.map((art) => (
              <FoundPicture
                key={art.id}
                art={art}
                name={name}
                saving={saving === art.id}
                disabled={saving !== null}
                onPick={() => void pick(art.id)}
                onView={(button) => {
                  opener.current = button;
                  view(art.id);
                }}
                onOpen={() => void openFound(at, art.id)}
              />
            ))}
          </HStack>
        </ScrollArea>
      )}
      <FoundPreview
        found={found}
        viewing={viewing}
        name={name}
        saving={saving !== null}
        returnFocus={() => (opener.current?.isConnected ? opener.current : toggle.current)}
        onView={view}
        onPick={(id) => void pick(id)}
        onOpen={(id) => void openFound(at, id)}
      />
    </Stack>
  );
}

function FoundPicture({
  art,
  name,
  saving,
  disabled,
  onPick,
  onView,
  onOpen,
}: {
  art: FoundArt;
  name: string;
  saving: boolean;
  disabled: boolean;
  onPick: () => void;
  onView: (button: HTMLElement) => void;
  onOpen: () => void;
}) {
  const site = FOUND_SITES[art.site];
  const size = art.size && `${art.size.width} × ${art.size.height}`;
  const what = [size, art.artist && `by ${art.artist}`, `from ${site}`].filter(Boolean).join(", ");
  return (
    <Box w="40" flexShrink="0">
      <Tooltip content={aboutFound(art)}>
        <chakra.button
          type="button"
          display="block"
          position="relative"
          w="full"
          h="32"
          rounded="md"
          overflow="hidden"
          bg="bg.subtle"
          cursor="pointer"
          focusRing="outside"
          _hover={{ bg: "bg.emphasized" }}
          _disabled={{ cursor: "default", opacity: saving ? 1 : 0.6 }}
          disabled={disabled}
          aria-label={`Use this for ${name}: ${what}`}
          onClick={onPick}
        >
          <Image
            src={convertFileSrc(art.path)}
            alt=""
            w="full"
            h="full"
            objectFit="contain"
            loading="lazy"
          />
          {art.official && (
            <Badge position="absolute" top="1" insetStart="1" colorPalette="green" variant="solid">
              Official
            </Badge>
          )}
          {saving && (
            <Center position="absolute" inset="0" bg="bg/70">
              <Spinner />
            </Center>
          )}
        </chakra.button>
      </Tooltip>
      <HStack gap="1" justify="space-between">
        <Box minW="0">
          <Text fontSize="xs" truncate>
            {site}
          </Text>
          <Text
            fontSize="xs"
            color={art.print?.quality === "small" ? "fg.warning" : "fg.muted"}
            fontVariantNumeric="tabular-nums"
          >
            {art.print ? `${art.print.dpi} DPI` : "Size not known"}
          </Text>
        </Box>
        <HStack gap="0" flexShrink="0">
          <Tooltip content="See it larger">
            <IconButton
              size="2xs"
              variant="ghost"
              aria-label={`See this one larger: ${what}`}
              onClick={(event) => onView(event.currentTarget)}
            >
              <LuZoomIn />
            </IconButton>
          </Tooltip>
          {art.hasPage && (
            <Tooltip content="Open its page">
              <IconButton
                size="2xs"
                variant="ghost"
                aria-label={`Open the page of this one: ${what}`}
                onClick={onOpen}
              >
                <LuExternalLink />
              </IconButton>
            </Tooltip>
          )}
        </HStack>
      </HStack>
    </Box>
  );
}

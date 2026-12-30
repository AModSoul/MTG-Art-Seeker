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
import { useState } from "react";
import { LuChevronDown, LuChevronUp, LuExternalLink } from "react-icons/lu";

import type { FoundArt } from "@/bindings/FoundArt";
import type { FoundSite } from "@/bindings/FoundSite";
import { openFound, pickFound, useThemed } from "@/themedStore";
import { ScrollArea } from "@mtg-art/ui/scroll-area";
import { Tooltip } from "@mtg-art/ui/tooltip";

const SITES: Record<FoundSite, string> = {
  wiki: "Wiki",
  danbooru: "Danbooru",
  wallhaven: "Wallhaven",
  deviantart: "DeviantArt",
  bluesky: "Bluesky",
  safebooru: "Safebooru.org",
  web: "Web search",
};

/** The pictures found for a row, to choose its art from. Once it has some, the others are a
 * click away. */
export function FoundPictures({ at, name, hasArt }: { at: number; name: string; hasArt: boolean }) {
  const found = useThemed((state) => state.board && state.found[state.board.id]?.[at]);
  const [open, setOpen] = useState(false);
  // The one being downloaded.
  const [saving, setSaving] = useState<number | null>(null);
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
    if (saved) setOpen(false);
  }

  const isOpen = open || !hasArt;
  return (
    <Stack gap="2">
      {hasArt && (
        <Button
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
                onOpen={() => void openFound(at, art.id)}
              />
            ))}
          </HStack>
        </ScrollArea>
      )}
    </Stack>
  );
}

/** What's known of a picture besides its size. */
function about(art: FoundArt): string {
  const by = art.artist ? `by ${art.artist}` : "artist not known";
  const details = [art.title, by, art.year && `posted ${art.year}`].filter(Boolean).join(", ");
  const larger = art.largerOnPage ? " Its page may have a larger copy." : "";
  const generated = art.maybeGenerated
    ? " Many newer pictures on this site are generated: check its page."
    : "";
  return `${details.charAt(0).toUpperCase()}${details.slice(1)}.${larger}${generated}`;
}

function FoundPicture({
  art,
  name,
  saving,
  disabled,
  onPick,
  onOpen,
}: {
  art: FoundArt;
  name: string;
  saving: boolean;
  disabled: boolean;
  onPick: () => void;
  onOpen: () => void;
}) {
  const site = SITES[art.site];
  const size = art.size && `${art.size.width} × ${art.size.height}`;
  const what = [size, art.artist && `by ${art.artist}`, `from ${site}`].filter(Boolean).join(", ");
  return (
    <Box w="40" flexShrink="0">
      <Tooltip content={about(art)}>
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
        {art.hasPage && (
          <Tooltip content="Open its page">
            <IconButton
              size="xs"
              variant="ghost"
              aria-label={`Open the page of this one: ${what}`}
              onClick={onOpen}
            >
              <LuExternalLink />
            </IconButton>
          </Tooltip>
        )}
      </HStack>
    </Box>
  );
}

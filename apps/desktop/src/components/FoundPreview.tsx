import {
  Badge,
  Button,
  Center,
  HStack,
  IconButton,
  Image,
  Spacer,
  Spinner,
  Text,
  VisuallyHidden,
} from "@chakra-ui/react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { useRef, useState } from "react";
import { LuCheck, LuChevronLeft, LuChevronRight, LuExternalLink } from "react-icons/lu";

import type { FoundArt } from "@/bindings/FoundArt";
import {
  DialogBody,
  DialogCloseTrigger,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogRoot,
  DialogTitle,
} from "@/components/ui/dialog";
import { useThemed } from "@/themedStore";
import { aboutFound, FOUND_SITES } from "@/utils/foundArt";
import { Alert } from "@mtg-art/ui/alert";

/** One of the pictures found for a row, large, before it's chosen. The others are an arrow
 * away. */
export function FoundPreview({
  found,
  viewing,
  name,
  saving,
  returnFocus,
  onView,
  onPick,
  onOpen,
}: {
  found: FoundArt[];
  /** The one shown, by its id; `null` while it's closed. */
  viewing: number | null;
  name: string;
  saving: boolean;
  /** What gets the focus once it's closed. */
  returnFocus: () => HTMLElement | null;
  onView: (id: number | null) => void;
  onPick: (id: number) => void;
  onOpen: (id: number) => void;
}) {
  const content = useRef<HTMLDivElement>(null);
  const at = found.findIndex((art) => art.id === viewing);
  const now = found[at];
  // The last one stays while the dialog animates out, though a new search may have taken it away.
  const [last, setLast] = useState<{ art: FoundArt; at: number; of: number } | null>(null);
  if (now && (last?.art !== now || last.of !== found.length)) {
    setLast({ art: now, at, of: found.length });
  }

  function step(by: number) {
    const next = now && found[at + by];
    if (next && !saving) onView(next.id);
  }

  return (
    <DialogRoot
      size="xl"
      lazyMount
      unmountOnExit
      scrollBehavior="inside"
      open={now !== undefined}
      // Where the arrow keys work from the start, whichever button is last pressed.
      initialFocusEl={() => content.current}
      finalFocusEl={returnFocus}
      onOpenChange={(event) => {
        if (!event.open) onView(null);
      }}
    >
      <DialogContent
        ref={content}
        my="4"
        maxH="calc(100% - 2rem)"
        onKeyDown={(event) => {
          if (event.key === "ArrowLeft") step(-1);
          if (event.key === "ArrowRight") step(1);
        }}
      >
        {last && (
          <>
            <DialogHeader>
              <DialogTitle>
                Picture {last.at + 1} of {last.of} for {name}
              </DialogTitle>
            </DialogHeader>
            <DialogBody>
              <Large key={last.art.id} art={last.art} name={name} />
            </DialogBody>
            <DialogFooter>
              {/* Not disabled at the ends, which would take the focus, and with it the arrow keys. */}
              <IconButton
                variant="outline"
                aria-label="Previous picture"
                aria-disabled={last.at === 0 || saving}
                onClick={() => step(-1)}
              >
                <LuChevronLeft />
              </IconButton>
              <IconButton
                variant="outline"
                aria-label="Next picture"
                aria-disabled={last.at === last.of - 1 || saving}
                onClick={() => step(1)}
              >
                <LuChevronRight />
              </IconButton>
              <Spacer />
              {last.art.hasPage && (
                <Button variant="outline" onClick={() => onOpen(last.art.id)}>
                  <LuExternalLink /> Open its page
                </Button>
              )}
              <Button
                loading={saving}
                onClick={() => {
                  // The button can't keep the focus while it's saving.
                  content.current?.focus();
                  onPick(last.art.id);
                }}
              >
                <LuCheck /> Use this
              </Button>
            </DialogFooter>
            <DialogCloseTrigger />
          </>
        )}
      </DialogContent>
    </DialogRoot>
  );
}

/** The picture itself, over the small one until it's there, and what's known of it. */
function Large({ art, name }: { art: FoundArt; name: string }) {
  const full = useThemed((state) => state.full[art.id]);
  const { size, print } = full ?? art;

  return (
    <>
      {/* What the rest of the dialog and the app's header leave of the window. */}
      <Center
        position="relative"
        h="calc(100dvh - 21rem)"
        minH="32"
        bg="bg.subtle"
        rounded="md"
        overflow="hidden"
      >
        <Image
          src={convertFileSrc(full?.path ?? art.path)}
          alt={`${art.title || "A picture"} from ${FOUND_SITES[art.site]}, for ${name}`}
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
      </Center>
      <HStack gap="2" mt="3" flexWrap="wrap">
        <Text fontWeight="medium">{FOUND_SITES[art.site]}</Text>
        {size && (
          <Text color="fg.muted" fontVariantNumeric="tabular-nums">
            {size.width} × {size.height}
          </Text>
        )}
        {print && (
          <Text
            color={print.quality === "small" ? "fg.warning" : "fg.muted"}
            fontVariantNumeric="tabular-nums"
          >
            {print.dpi} DPI
          </Text>
        )}
        {art.official && (
          <Badge colorPalette="green" variant="solid">
            Official
          </Badge>
        )}
      </HStack>
      <Text fontSize="sm" color="fg.muted">
        {aboutFound(art)}
      </Text>
      {full === null && (
        <Alert
          status="warning"
          size="sm"
          mt="2"
          title="The whole picture couldn't be loaded, so this is the small one. Its page may still have it."
        />
      )}
    </>
  );
}

import { Button, HStack, List, Stack, Text } from "@chakra-ui/react";
import { useId, useState } from "react";

import {
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogRoot,
  DialogTitle,
} from "@/components/ui/dialog";
import { useSettings } from "@/store";
import { allowNsfw } from "@/themedStore";
import { Alert } from "@mtg-art/ui/alert";
import { Checkbox } from "@mtg-art/ui/checkbox";
import { Switch } from "@mtg-art/ui/switch";

/** Switches every themed deck's searches between what's safe for work and anything. Allowing
 * anything asks first. */
export function SafeSearch() {
  const allowed = useSettings((state) => state.settings?.allowNsfw ?? false);
  const [asking, setAsking] = useState(false);
  const [understood, setUnderstood] = useState(false);
  const help = useId();
  return (
    <Stack gap="1.5">
      <HStack gap="2.5" fontSize="sm" fontWeight="medium">
        {/* A way back for a pointer; the switch, which says what it does, is everyone's. */}
        <Text
          as="span"
          aria-hidden
          color={allowed ? "fg.muted" : "fg"}
          cursor={allowed ? "pointer" : undefined}
          onClick={() => {
            if (allowed) void allowNsfw(false);
          }}
        >
          Safe Search
        </Text>
        <Switch
          colorPalette="orange"
          inputProps={{ "aria-describedby": help }}
          // Until the user answers it's where they put it. Otherwise it would have nothing to go
          // back from, and the next click would say it's off.
          checked={allowed || asking}
          onCheckedChange={(event) => {
            if (event.checked) {
              // Here, since a dialog that's still closing is opened again as it was.
              setUnderstood(false);
              setAsking(true);
            } else {
              void allowNsfw(false);
            }
          }}
        >
          <Text as="span" color={allowed ? "fg" : "fg.muted"}>
            Allow NSFW
          </Text>
        </Switch>
      </HStack>
      <Text id={help} fontSize="xs" color="fg.muted">
        With Safe Search, art sites are asked only for what they rate as safe for work, and Bluesky
        isn't searched. Wikis aren't filtered, and what you see when you look on ArtStation or
        DeviantArt goes by your account there.
      </Text>
      <DialogRoot
        role="alertdialog"
        open={asking}
        lazyMount
        unmountOnExit
        closeOnInteractOutside={false}
        onOpenChange={(event) => setAsking(event.open)}
      >
        <DialogContent>
          <AllowNsfw
            understood={understood}
            onUnderstand={setUnderstood}
            onCancel={() => setAsking(false)}
            onAllow={() => {
              void allowNsfw(true);
              setAsking(false);
            }}
          />
        </DialogContent>
      </DialogRoot>
    </Stack>
  );
}

/** What turning Safe Search off means, which the user has to say they understand. */
function AllowNsfw({
  understood,
  onUnderstand,
  onCancel,
  onAllow,
}: {
  understood: boolean;
  onUnderstand: (understood: boolean) => void;
  onCancel: () => void;
  onAllow: () => void;
}) {
  return (
    <>
      <DialogHeader>
        <DialogTitle>Allow NSFW content?</DialogTitle>
      </DialogHeader>
      <DialogBody>
        <Stack gap="4">
          <Alert status="warning" title="You may see adult content">
            {/* Read out as the dialog opens. */}
            <DialogDescription color="inherit">
              With Safe Search off, results can include nudity, sexual content, graphic violence and
              other material that isn't suitable for work or for anyone under 18.
            </DialogDescription>
          </Alert>
          <List.Root ps="5" gap="1" fontSize="sm" color="fg.muted">
            <List.Item>
              Searches also include Bluesky, and pictures that art sites rate as mature.
            </List.Item>
            <List.Item>
              This applies to all your themed decks, starting with your next search.
            </List.Item>
            <List.Item>You can turn Safe Search back on at any time.</List.Item>
          </List.Root>
          <Checkbox
            checked={understood}
            onCheckedChange={(event) => onUnderstand(event.checked === true)}
          >
            I'm 18 or older, and I understand that I may see NSFW content.
          </Checkbox>
        </Stack>
      </DialogBody>
      <DialogFooter>
        <Button variant="outline" onClick={onCancel}>
          Keep Safe Search on
        </Button>
        <Button colorPalette="orange" disabled={!understood} onClick={onAllow}>
          Allow NSFW
        </Button>
      </DialogFooter>
    </>
  );
}

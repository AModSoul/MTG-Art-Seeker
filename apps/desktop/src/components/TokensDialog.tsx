import { Button, HStack, List, Text } from "@chakra-ui/react";
import { useState } from "react";

import {
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogRoot,
  DialogTitle,
} from "@/components/ui/dialog";
import { Checkbox } from "@mtg-art/ui/checkbox";
import { ScrollArea } from "@mtg-art/ui/scroll-area";
import { answerTokens, useRun } from "@/store";

/** Asks, once the run has looked up its cards, whether to add the tokens and
 * emblems they make to it. "Don't ask again" makes the answer the setting. */
export function TokensDialog() {
  const tokens = useRun((state) => state.tokens);
  // The last list stays while the dialog animates out, so it keeps its title.
  const [shown, setShown] = useState(tokens);
  if (tokens !== null && tokens !== shown) setShown(tokens);
  const [remember, setRemember] = useState(false);
  const answer = (importThem: boolean) => {
    void answerTokens(importThem, remember);
    setRemember(false);
  };
  const count = shown?.length ?? 0;

  return (
    <DialogRoot
      role="alertdialog"
      open={tokens !== null}
      closeOnInteractOutside={false}
      onOpenChange={(event) => {
        // Escape, or the window closing it: don't add them, and ask next time.
        if (!event.open && useRun.getState().tokens !== null) {
          void answerTokens(false);
          setRemember(false);
        }
      }}
    >
      <DialogContent>
        <DialogHeader>
          <DialogTitle>
            Found {count} related {count === 1 ? "token" : "tokens"}
          </DialogTitle>
        </DialogHeader>
        <DialogBody>
          <ScrollArea maxH="60" label="Related tokens">
            <List.Root variant="plain" gap="1" fontSize="sm">
              {shown?.map((token) => (
                <List.Item key={token}>{token}</List.Item>
              ))}
            </List.Root>
          </ScrollArea>
          <Text mt="4">Import {count === 1 ? "it" : "them"} now?</Text>
        </DialogBody>
        <DialogFooter justifyContent="space-between">
          <Checkbox
            size="sm"
            checked={remember}
            onCheckedChange={(event) => setRemember(event.checked === true)}
          >
            Don't ask again
          </Checkbox>
          <HStack gap="3">
            <Button variant="outline" onClick={() => answer(false)}>
              Not now
            </Button>
            <Button onClick={() => answer(true)}>Import tokens</Button>
          </HStack>
        </DialogFooter>
      </DialogContent>
    </DialogRoot>
  );
}

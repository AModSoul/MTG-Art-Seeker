import { Button, IconButton, Input, Stack } from "@chakra-ui/react";
import { useState } from "react";
import { LuSlidersHorizontal } from "react-icons/lu";

import type { Board } from "@/bindings/Board";
import {
  DialogBody,
  DialogCloseTrigger,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogRoot,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog";
import { editBoard } from "@/themedStore";
import { SHAPES } from "@/utils/foundArt";
import { findOption } from "@/utils/options";
import { Field } from "@mtg-art/ui/field";
import { SegmentedControl } from "@mtg-art/ui/segmented-control";
import { Tooltip } from "@mtg-art/ui/tooltip";

/** What a deck is called, and how its art is searched for. */
export function ThemedOptions({ board }: { board: Board }) {
  const [open, setOpen] = useState(false);
  return (
    <DialogRoot open={open} lazyMount unmountOnExit onOpenChange={(event) => setOpen(event.open)}>
      <Tooltip content="Search options">
        <DialogTrigger asChild>
          <IconButton size="sm" variant="ghost" aria-label="Search options">
            <LuSlidersHorizontal />
          </IconButton>
        </DialogTrigger>
      </Tooltip>
      <DialogContent>
        <Options board={board} onDone={() => setOpen(false)} />
        <DialogCloseTrigger />
      </DialogContent>
    </DialogRoot>
  );
}

function Options({ board, onDone }: { board: Board; onDone: () => void }) {
  const [title, setTitle] = useState(board.title);
  const [theme, setTheme] = useState(board.theme);
  const [saving, setSaving] = useState(false);

  async function save() {
    setSaving(true);
    const saved = await editBoard({ title, theme });
    // Otherwise what was typed is still here to try again.
    if (saved) onDone();
    else setSaving(false);
  }

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <DialogHeader>
        <DialogTitle>Search options</DialogTitle>
      </DialogHeader>
      <DialogBody>
        <Stack gap="4">
          <Field label="Deck's name">
            <Input value={title} onChange={(event) => setTitle(event.target.value)} />
          </Field>
          <Field label="Theme">
            <Input
              value={theme.name}
              onChange={(event) => setTheme({ ...theme, name: event.target.value })}
            />
          </Field>
          <Field
            label="Word to search with"
            helperText="Added to each search. The theme, if blank."
          >
            <Input
              value={theme.search}
              onChange={(event) => setTheme({ ...theme, search: event.target.value })}
            />
          </Field>
          <Field
            label="Leave out"
            helperText="Pictures tagged or described with any of these, separated by commas."
          >
            <Input
              value={theme.leaveOut}
              placeholder="chibi, cosplay"
              onChange={(event) => setTheme({ ...theme, leaveOut: event.target.value })}
            />
          </Field>
          <Field
            label="Wikis"
            helperText="For official art, separated by commas. If blank, the Fandom wiki named after the theme."
          >
            <Input
              value={theme.wikis}
              placeholder="zelda.fandom.com"
              spellCheck={false}
              onChange={(event) => setTheme({ ...theme, wikis: event.target.value })}
            />
          </Field>
          <Field
            label="Shape to look for"
            helperText="Any other is left out of each search. Wide fits a normal card's art box, and tall a full-art card. A card can have its own."
          >
            <SegmentedControl
              size="sm"
              aria-label="Shape to look for"
              value={theme.shape ?? "any"}
              items={SHAPES}
              onValueChange={(event) => {
                const shape = findOption(SHAPES, event.value);
                if (shape) setTheme({ ...theme, shape: shape === "any" ? null : shape });
              }}
            />
          </Field>
        </Stack>
      </DialogBody>
      <DialogFooter>
        <Button variant="outline" onClick={onDone}>
          Cancel
        </Button>
        <Button type="submit" loading={saving}>
          Save
        </Button>
      </DialogFooter>
    </form>
  );
}

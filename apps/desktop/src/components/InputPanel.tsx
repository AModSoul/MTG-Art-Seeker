import {
  Button,
  Flex,
  HStack,
  IconButton,
  Input,
  Stack,
  Tabs,
  Text,
  Textarea,
} from "@chakra-ui/react";
import { open } from "@tauri-apps/plugin-dialog";
import { memo, useEffect, useState } from "react";
import { LuDownload, LuFileText, LuFolderOpen, LuSquare, LuX } from "react-icons/lu";
import { useShallow } from "zustand/react/shallow";

import { api } from "@/api";
import { DeckPicker } from "@/components/DeckPicker";
import type { ListFile } from "@/bindings/ListFile";
import type { ParsedList } from "@/bindings/ParsedList";
import type { PresetInfo } from "@/bindings/PresetInfo";
import type { RunInput } from "@/bindings/RunInput";
import { DataListItem, DataListRoot } from "@mtg-art/ui/data-list";
import { Field } from "@mtg-art/ui/field";
import { Radio, RadioGroup } from "@mtg-art/ui/radio";
import { Tooltip } from "@mtg-art/ui/tooltip";
import { showError } from "@/notify";
import {
  cancelRun,
  chooseOutputDir,
  type InputTab,
  startRun,
  useInput,
  useRun,
  useSettings,
} from "@/store";
import { findOption, type Option } from "@/utils/options";

const TABS: Option<InputTab>[] = [
  { value: "list", label: "Card list" },
  { value: "search", label: "Search" },
  { value: "preset", label: "Presets" },
  { value: "deck", label: "Decks" },
];

const LIST_PLACEHOLDER = `Paste a card list, one card per line:

Damnation
4 Lightning Bolt
Karn, Scion of Urza (DOM) 1
1 Sol Ring (C21) 263 *F*`;

/** Sets part of what's about to be downloaded. The same function every render, so the
 * memoized parts of the panel below aren't drawn again for a change that isn't theirs. */
const setInput: ReturnType<typeof useInput.getState>["setInput"] = (patch) =>
  useInput.getState().setInput(patch);
const setText = (text: string) => setInput({ text });
const setFolder = (folder: string) => setInput({ folder });
const setFromFile = (file: ListFile) => setInput({ text: file.text, folder: file.name });

export function InputPanel() {
  // Only what the Download button needs: each tab reads the rest itself, so a keystroke in
  // the card list draws the list again, not the other tabs (which are drawn, though hidden).
  const { tab, text, folder, query, presetId, deck, deckFolder } = useInput(
    useShallow((state) => ({
      tab: state.tab,
      text: state.text,
      folder: state.folder,
      query: state.query,
      presetId: state.presetId,
      deck: state.deck,
      deckFolder: state.deckFolder,
    })),
  );
  const running = useRun((state) => state.running);
  const parsed = useParsedList(text);

  const input: RunInput | null =
    tab === "list"
      ? parsed && parsed.cards.length > 0
        ? { kind: "list", text, folder }
        : null
      : tab === "search"
        ? query.trim()
          ? { kind: "search", query: query.trim() }
          : null
        : tab === "preset"
          ? presetId
            ? { kind: "preset", id: presetId }
            : null
          : deck
            ? { kind: "deck", fileName: deck.fileName, folder: deckFolder }
            : null;

  return (
    <Flex direction="column" h="full" p="5" gap="4">
      <Tabs.Root
        value={tab}
        onValueChange={(event) => {
          const chosen = findOption(TABS, event.value);
          if (chosen) setInput({ tab: chosen });
        }}
        variant="enclosed"
        fitted
        flex="1"
        display="flex"
        flexDirection="column"
        minH="0"
      >
        <Tabs.List>
          {TABS.map((option) => (
            <Tabs.Trigger key={option.value} value={option.value} whiteSpace="nowrap">
              {option.label}
            </Tabs.Trigger>
          ))}
        </Tabs.List>

        <Tabs.Content value="list" flex="1" display="flex" flexDirection="column" gap="2" minH="0">
          <ListInput text={text} parsed={parsed} onChange={setText} onOpen={setFromFile} />
          <SubFolder
            label="Folder for this list"
            placeholder="Atraxa deck"
            folder={folder}
            onChange={setFolder}
          />
        </Tabs.Content>
        <Tabs.Content value="search">
          <SearchTab />
        </Tabs.Content>
        <Tabs.Content value="preset">
          <PresetTab />
        </Tabs.Content>
        <Tabs.Content value="deck" flex="1" display="flex" flexDirection="column" gap="2" minH="0">
          <DeckTab />
        </Tabs.Content>
      </Tabs.Root>

      <OutputFolder />

      {running ? (
        <Button colorPalette="red" variant="subtle" onClick={cancelRun}>
          <LuSquare /> Cancel
        </Button>
      ) : (
        <Button disabled={!input} onClick={() => input && void startRun(input)}>
          <LuDownload /> Download art
        </Button>
      )}
    </Flex>
  );
}

function ListInput({
  text,
  parsed,
  onChange,
  onOpen,
}: {
  text: string;
  parsed: ParsedList | null;
  onChange: (text: string) => void;
  onOpen: (file: ListFile) => void;
}) {
  async function openList() {
    const path = await open({
      multiple: false,
      filters: [
        { name: "Card lists", extensions: ["txt", "dec", "dek", "csv", "md"] },
        { name: "All files", extensions: ["*"] },
      ],
    });
    if (typeof path !== "string") return;
    try {
      onOpen(await api.readCardList(path));
    } catch (error) {
      showError("Couldn't open the list", error);
    }
  }

  return (
    <>
      <Textarea
        value={text}
        onChange={(event) => onChange(event.target.value)}
        placeholder={LIST_PLACEHOLDER}
        aria-label="Card list"
        fontFamily="mono"
        fontSize="sm"
        flex="1"
        minH="60"
        resize="none"
        spellCheck={false}
      />
      <HStack justify="space-between">
        <HStack gap="2">
          <Text fontSize="sm" color="fg.muted">
            {listSummary(parsed)}
          </Text>
          {text && (
            <Button size="xs" variant="ghost" onClick={() => onChange("")}>
              <LuX /> Clear
            </Button>
          )}
        </HStack>
        <Button size="xs" variant="outline" onClick={() => void openList()}>
          <LuFileText /> Open file…
        </Button>
      </HStack>
    </>
  );
}

/** The folder a list's or deck's art goes in, shown when the setting for it is on. */
const SubFolder = memo(function SubFolder({
  label,
  placeholder,
  folder,
  onChange,
}: {
  label: string;
  placeholder: string;
  folder: string;
  onChange: (folder: string) => void;
}) {
  const listFolders = useSettings((state) => state.settings?.listFolders);
  if (!listFolders) return null;

  return (
    <Field
      label={label}
      helperText="Inside the folder below. Leave it empty to save there directly."
    >
      <Input
        value={folder}
        onChange={(event) => onChange(event.target.value)}
        placeholder={placeholder}
        size="sm"
        spellCheck={false}
      />
    </Field>
  );
});

/** The Search tab: what it holds is its own to read, so typing elsewhere doesn't draw it. */
const SearchTab = memo(function SearchTab() {
  const query = useInput((state) => state.query);
  return <SearchInput query={query} onChange={setQuery} />;
});
const setQuery = (query: string) => setInput({ query });

function SearchInput({ query, onChange }: { query: string; onChange: (query: string) => void }) {
  const settings = useSettings((state) => state.settings);
  const [count, setCount] = useState<{ query: string; total: number } | null>(null);
  const [counting, setCounting] = useState(false);

  async function countMatches() {
    if (!settings || !query.trim()) return;
    setCounting(true);
    try {
      setCount({ query, total: await api.countSearch(query.trim(), settings) });
    } catch (error) {
      showError("Search failed", error);
    } finally {
      setCounting(false);
    }
  }

  return (
    <Stack gap="3">
      <Field
        label="Scryfall search"
        helperText="Anything Scryfall's search takes. Every matching card is downloaded."
      >
        <Input
          value={query}
          onChange={(event) => onChange(event.target.value)}
          onKeyDown={(event) => event.key === "Enter" && void countMatches()}
          placeholder="set:mh2 t:creature pow>=3"
          fontFamily="mono"
          spellCheck={false}
        />
      </Field>
      <HStack>
        <Button
          size="sm"
          variant="outline"
          onClick={() => void countMatches()}
          loading={counting}
          disabled={!query.trim()}
        >
          Count matches
        </Button>
        {count && count.query === query && (
          <Text fontSize="sm" color="fg.muted">
            {count.total.toLocaleString()} {count.total === 1 ? "card matches" : "cards match"}
          </Text>
        )}
      </HStack>
    </Stack>
  );
}

/** The Presets tab, which reads its own choice, as the Search tab does. */
const PresetTab = memo(function PresetTab() {
  const presetId = useInput((state) => state.presetId);
  return <PresetInput presetId={presetId} onChange={setPresetId} />;
});
const setPresetId = (presetId: string) => setInput({ presetId });

/** The Decks tab: the picker, and the folder for the deck picked. Its own to read, as the
 * Search tab is. */
const DeckTab = memo(function DeckTab() {
  const deck = useInput((state) => state.deck);
  const deckFolder = useInput((state) => state.deckFolder);
  return (
    <>
      <DeckPicker />
      {deck && (
        <SubFolder
          label="Folder for this deck"
          placeholder={deck.name}
          folder={deckFolder}
          onChange={setDeckFolder}
        />
      )}
    </>
  );
});
const setDeckFolder = (deckFolder: string) => setInput({ deckFolder });

function PresetInput({
  presetId,
  onChange,
}: {
  presetId: string;
  onChange: (presetId: string) => void;
}) {
  const presets = usePresets();
  return (
    <RadioGroup value={presetId} onValueChange={(event) => event.value && onChange(event.value)}>
      <Stack gap="3">
        <Text fontSize="sm" color="fg.muted">
          Lists of the most-played Commander cards, from EDHREC.
        </Text>
        {presets.map((preset) => (
          <Radio key={preset.id} value={preset.id}>
            {preset.label}
          </Radio>
        ))}
      </Stack>
    </RadioGroup>
  );
}

const OutputFolder = memo(function OutputFolder() {
  const outputDir = useSettings((state) => state.settings?.outputDir);
  if (!outputDir) return null;

  return (
    <HStack gap="2" align="end">
      <DataListRoot flex="1" minW="0">
        <DataListItem
          label="Saving to"
          value={
            <Tooltip content={outputDir}>
              <Text truncate>{outputDir}</Text>
            </Tooltip>
          }
        />
      </DataListRoot>
      <Tooltip content="Choose a folder">
        <IconButton
          size="xs"
          variant="ghost"
          aria-label="Choose the folder art is saved to"
          onClick={() => void chooseOutputDir()}
        >
          <LuFolderOpen />
        </IconButton>
      </Tooltip>
    </HStack>
  );
});

function listSummary(parsed: ParsedList | null): string {
  if (!parsed || (parsed.cards.length === 0 && parsed.skipped.length === 0)) return "No cards yet";
  const cards = `${parsed.cards.length} ${parsed.cards.length === 1 ? "card" : "cards"}`;
  const skipped = parsed.skipped.length;
  if (skipped === 0) return cards;
  return `${cards} · ${skipped} ${skipped === 1 ? "heading or comment" : "headings and comments"} skipped`;
}

/** The list as the Rust parser reads it, re-read a moment after typing stops. */
function useParsedList(text: string): ParsedList | null {
  const [parsed, setParsed] = useState<ParsedList | null>(null);
  useEffect(() => {
    let current = true;
    const timer = setTimeout(() => {
      api.parseCardList(text).then(
        (result) => current && setParsed(result),
        () => current && setParsed(null),
      );
    }, 200);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [text]);
  return parsed;
}

function usePresets(): PresetInfo[] {
  const [presets, setPresets] = useState<PresetInfo[]>([]);
  useEffect(() => {
    api.listPresets().then(setPresets, () => setPresets([]));
  }, []);
  return presets;
}

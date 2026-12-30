import {
  Box,
  Button,
  Container,
  Grid,
  Heading,
  HStack,
  IconButton,
  Input,
  Stack,
  Text,
  Textarea,
} from "@chakra-ui/react";
import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { LuFileText, LuPalette, LuTrash2 } from "react-icons/lu";

import { api } from "@/api";
import type { BoardSummary } from "@/bindings/BoardSummary";
import { showError } from "@/notify";
import { createBoard, deleteBoard, loadBoards, openBoard, useThemed } from "@/themedStore";
import { EmptyState } from "@mtg-art/ui/empty-state";
import { Field } from "@mtg-art/ui/field";
import { ScrollArea } from "@mtg-art/ui/scroll-area";
import { Skeleton } from "@mtg-art/ui/skeleton";
import { Tooltip } from "@mtg-art/ui/tooltip";

const LIST_PLACEHOLDER = `Paste your spreadsheet's cells with their header row, JSON, or a card list:

Card Name	Nickname
Sol Ring	The Triforce
Command Tower	Hyrule Castle`;

/** The user's themed decks, and a form to start another. */
export function ThemedDecks() {
  const boards = useThemed((state) => state.boards);

  useEffect(() => {
    void loadBoards();
  }, []);

  return (
    <ScrollArea h="full">
      <Container maxW="6xl" py="6">
        <Grid templateColumns={{ base: "1fr", lg: "1fr 1fr" }} gap="10" alignItems="start">
          <NewDeck />
          <Stack as="section" gap="3" aria-labelledby="themed-decks">
            <Heading as="h2" size="lg" id="themed-decks">
              Your themed decks
            </Heading>
            {boards === null ? (
              <Skeleton h="16" aria-hidden />
            ) : boards.length === 0 ? (
              <EmptyState
                icon={<LuPalette />}
                title="No themed decks yet"
                description="Start one from your deck's list, and find art for each card."
              />
            ) : (
              boards.map((board) => <DeckLine key={board.id} board={board} />)
            )}
          </Stack>
        </Grid>
      </Container>
    </ScrollArea>
  );
}

function NewDeck() {
  const [text, setText] = useState("");
  const [title, setTitle] = useState("");
  const [fileName, setFileName] = useState("");
  const [theme, setTheme] = useState("");
  const [search, setSearch] = useState("");
  const [starting, setStarting] = useState(false);

  async function openList() {
    const path = await open({
      multiple: false,
      filters: [
        { name: "Wish lists", extensions: ["csv", "tsv", "json", "txt"] },
        { name: "All files", extensions: ["*"] },
      ],
    });
    if (typeof path !== "string") return;
    try {
      const file = await api.readCardList(path);
      setText(file.text);
      setFileName(file.name);
    } catch (error) {
      showError("Couldn't open the list", error);
    }
  }

  async function start() {
    setStarting(true);
    // Once it has, the deck is shown in this form's place.
    const named = {
      name: theme.trim(),
      search: search.trim(),
      leaveOut: "",
      wikis: "",
      shape: null,
    };
    if (!(await createBoard(text, title, fileName, named))) setStarting(false);
  }

  return (
    <Stack as="section" gap="4" aria-labelledby="new-themed-deck">
      <Stack gap="1">
        <Heading as="h2" size="lg" id="new-themed-deck">
          Start a themed deck
        </Heading>
        <Text color="fg.muted">
          For a deck reskinned as something else: find fan art and official art for each card, and
          keep who made it.
        </Text>
      </Stack>
      <Field label="Theme" helperText="What the deck is reskinned as.">
        <Input
          value={theme}
          onChange={(event) => setTheme(event.target.value)}
          placeholder="The Legend of Zelda"
        />
      </Field>
      <Field label="Word to search with" helperText="Added to each search. The theme, if blank.">
        <Input
          value={search}
          onChange={(event) => setSearch(event.target.value)}
          placeholder="zelda"
        />
      </Field>
      <Field
        label="Deck's name"
        helperText={
          fileName
            ? `If blank, the name in the list, or else its file's: ${fileName}.`
            : "If blank, the name in the list."
        }
      >
        <Input
          value={title}
          onChange={(event) => setTitle(event.target.value)}
          placeholder="Hyrule"
        />
      </Field>
      <Field label="Cards">
        <Textarea
          value={text}
          onChange={(event) => {
            setText(event.target.value);
            // Emptied to paste another list, which isn't that file's.
            if (!event.target.value) setFileName("");
          }}
          placeholder={LIST_PLACEHOLDER}
          fontFamily="mono"
          fontSize="sm"
          rows={10}
          resize="vertical"
          spellCheck={false}
        />
      </Field>
      <HStack>
        <Button variant="outline" onClick={() => void openList()}>
          <LuFileText /> Open a file…
        </Button>
        <Button
          flex="1"
          disabled={!text.trim()}
          loading={starting}
          loadingText="Looking the cards up…"
          onClick={() => void start()}
        >
          <LuPalette /> Start the deck
        </Button>
      </HStack>
    </Stack>
  );
}

function DeckLine({ board }: { board: BoardSummary }) {
  // Removing takes two clicks: it can't be undone.
  const [removing, setRemoving] = useState(false);
  const title = board.title || "Untitled deck";
  return (
    <HStack borderWidth="1px" rounded="md" p="3" gap="2">
      <Box flex="1" minW="0">
        <Text fontWeight="medium" truncate>
          {title}
        </Text>
        <Text fontSize="sm" color="fg.muted" fontVariantNumeric="tabular-nums">
          Art for {board.picked} of {board.rows}
        </Text>
      </Box>
      {removing ? (
        <>
          <Text fontSize="sm">Remove it? Its art stays.</Text>
          <Button
            size="sm"
            colorPalette="red"
            variant="subtle"
            aria-label={`Remove ${title}`}
            onClick={() => void deleteBoard(board.id)}
          >
            Remove
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setRemoving(false)}>
            Keep
          </Button>
        </>
      ) : (
        <>
          <Button
            size="sm"
            variant="subtle"
            aria-label={`Open ${title}`}
            onClick={() => void openBoard(board.id)}
          >
            Open
          </Button>
          <Tooltip content="Remove from this list">
            <IconButton
              size="sm"
              variant="ghost"
              aria-label={`Remove ${title} from this list`}
              onClick={() => setRemoving(true)}
            >
              <LuTrash2 />
            </IconButton>
          </Tooltip>
        </>
      )}
    </HStack>
  );
}

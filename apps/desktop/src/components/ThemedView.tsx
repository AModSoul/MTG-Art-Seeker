import { useThemed } from "@/themedStore";

import { ThemedBoard } from "@/components/ThemedBoard";
import { ThemedDecks } from "@/components/ThemedDecks";

/** Themed decks: the one that's open, or all of them. */
export function ThemedView() {
  const board = useThemed((state) => state.board);
  // Another deck's rows are others', whatever was typed in these.
  return board ? <ThemedBoard key={board.id} board={board} /> : <ThemedDecks />;
}

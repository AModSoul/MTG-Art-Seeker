import { Button } from "@chakra-ui/react";
import { LuDownload, LuPalette } from "react-icons/lu";

import { HEADER_BUTTON } from "@/layout";
import { showThemed, useThemed } from "@/themedStore";

/** Goes to the user's themed decks, and back to downloading cards' own art. */
export function ThemedButton() {
  const shown = useThemed((state) => state.shown);
  return (
    <Button {...HEADER_BUTTON} onClick={() => showThemed(!shown)}>
      {shown ? <LuDownload /> : <LuPalette />}
      {shown ? "Card art" : "Themed decks"}
    </Button>
  );
}

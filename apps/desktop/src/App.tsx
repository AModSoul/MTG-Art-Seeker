import { Box, Center, Flex, Grid, Spinner } from "@chakra-ui/react";
import { useEffect } from "react";

import { AppHeader } from "@/components/AppHeader";
import { FoundArtDialog } from "@/components/FoundArtDialog";
import { InputPanel } from "@/components/InputPanel";
import { PageImagesDialog } from "@/components/PageImagesDialog";
import { RunView } from "@/components/RunView";
import { ThemedView } from "@/components/ThemedView";
import { TokensDialog } from "@/components/TokensDialog";
import { onWindowResized, setMinWindowWidth } from "@/appWindow";
import { ScrollArea } from "@mtg-art/ui/scroll-area";
import { showError } from "@/notify";
import { useLayout, useSettings } from "@/store";
import { useThemed } from "@/themedStore";

/** The input panel's width, in pixels, whatever the window's. */
const INPUT_PANEL_WIDTH = 400;

/** How long the window's size must hold still, in milliseconds, before it's checked again. */
const RESIZE_SETTLES_MS = 150;

/** Keeps the window wide enough for both panels: as the run panel's narrowest changes, and
 * again once a resize settles, since a window maximized or full screen as it changed is only
 * widened once it's back to its own size. */
function useWindowWideEnough() {
  const runPanelMin = useLayout((state) => state.runPanelMin);

  useEffect(() => {
    keepWideEnough(runPanelMin);
  }, [runPanelMin]);

  useEffect(() => {
    let current = true;
    let stop: (() => void) | undefined;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const settled = () => {
      clearTimeout(timer);
      timer = setTimeout(() => keepWideEnough(useLayout.getState().runPanelMin), RESIZE_SETTLES_MS);
    };
    onWindowResized(settled).then(
      (unlisten) => {
        if (current) stop = unlisten;
        else unlisten();
      },
      () => {},
    );
    return () => {
      current = false;
      clearTimeout(timer);
      stop?.();
    };
  }, []);
}

function keepWideEnough(runPanelMin: number) {
  setMinWindowWidth(INPUT_PANEL_WIDTH + runPanelMin).catch((cause: unknown) =>
    // One toast, however many tries fail.
    showError("Couldn't keep the window wide enough for the table", cause, {
      id: "window-min-width",
    }),
  );
}

export function App() {
  const loaded = useSettings((state) => state.settings !== null);
  const load = useSettings((state) => state.load);
  const themed = useThemed((state) => state.shown);

  useEffect(() => {
    void load();
  }, [load]);

  useWindowWideEnough();

  return (
    <Flex direction="column" h="100vh" bg="bg">
      <AppHeader />
      {!loaded ? (
        <Center flex="1">
          <Spinner />
        </Center>
      ) : themed ? (
        <Box flex="1" minH="0">
          <ThemedView />
        </Box>
      ) : (
        // The input panel keeps its width and the run panel takes the rest. The window is
        // kept wide enough for the run panel's table; the grid itself never asks for more
        // than the window has, so the page never scrolls.
        <Grid templateColumns={`${INPUT_PANEL_WIDTH}px minmax(0, 1fr)`} flex="1" minH="0">
          {/* Full height, so the panel's own lists scroll before it does. */}
          <ScrollArea borderEndWidth="1px" minH="0" contentProps={{ h: "full" }}>
            <InputPanel />
          </ScrollArea>
          <Box minH="0" minW="0">
            <RunView />
          </Box>
        </Grid>
      )}
      <FoundArtDialog />
      <PageImagesDialog />
      <TokensDialog />
    </Flex>
  );
}

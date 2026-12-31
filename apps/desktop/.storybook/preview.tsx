import { previewFor, resetUi } from "@mtg-art/ui/storybook";
import type { Preview } from "@storybook/react-vite";
import { convertFileSrc } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { relaunch } from "@tauri-apps/plugin-process";
import { check } from "@tauri-apps/plugin-updater";
import { mocked, sb } from "storybook/test";

import { allDecks } from "../src/__fixtures__/decks.ts";
import { cardData, presets } from "../src/__fixtures__/run.ts";
import { defaultSettings, installedCardAnvil } from "../src/__fixtures__/settings.ts";
import { hyrule } from "../src/__fixtures__/themed.ts";
import { api } from "../src/api.ts";
import {
  closeWindow,
  isWindowMaximized,
  minimizeWindow,
  onWindowResized,
  setMinWindowWidth,
  toggleMaximizeWindow,
  windowFrame,
} from "../src/appWindow.ts";
import { useCardAnvil, useInput, useLayout, useRun, useSettings } from "../src/store.ts";
import { system } from "../src/theme.ts";
import { useThemed, useThemedLayout } from "../src/themedStore.ts";

// Storybook has no Tauri backend, so every module that reaches it is mocked.
// Each export becomes a spy; the defaults below make the app behave as if the
// Rust side answered, and a story overrides them with `mocked(api.x)` in its
// `beforeEach`.
sb.mock(import("../src/api.ts"));
sb.mock(import("../src/appWindow.ts"));
sb.mock(import("@tauri-apps/api/core"));
sb.mock(import("@tauri-apps/api/window"));
sb.mock(import("@tauri-apps/plugin-dialog"));
sb.mock(import("@tauri-apps/plugin-process"));
sb.mock(import("@tauri-apps/plugin-updater"));

/** Stands in for saved art; tests never touch the network. */
const PLACEHOLDER_ART = `data:image/svg+xml,${encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 3"><rect width="4" height="3" fill="#7c6f64"/></svg>',
)}`;

const preview: Preview = {
  // The app's own system, whose dialogs and drawers open below its header.
  ...previewFor(system),
  beforeEach: () => {
    mocked(api.getSettings).mockResolvedValue(defaultSettings);
    mocked(api.saveSettings).mockResolvedValue();
    mocked(api.parseCardList).mockResolvedValue({ cards: [], skipped: [] });
    mocked(api.listPresets).mockResolvedValue(presets);
    mocked(api.countSearch).mockResolvedValue(0);
    mocked(api.readCardList).mockResolvedValue({ text: "", name: "" });
    mocked(api.searchDecks).mockResolvedValue(allDecks);
    mocked(api.deckBox).mockResolvedValue(null);
    mocked(api.cardDataStatus).mockResolvedValue(cardData);
    mocked(api.openDiscord).mockResolvedValue();
    mocked(api.sendToCardAnvil).mockResolvedValue({ outcome: "delivered", images: 1 });
    mocked(api.cardAnvilTaken).mockResolvedValue(false);
    mocked(api.cardAnvilStatus).mockResolvedValue(installedCardAnvil);
    mocked(api.openCardAnvilSite).mockResolvedValue();
    mocked(api.cancelRun).mockResolvedValue();
    mocked(api.importTokens).mockResolvedValue();
    mocked(api.revealFile).mockResolvedValue();
    mocked(api.openFolder).mockResolvedValue();
    mocked(api.startRun).mockResolvedValue(1);
    mocked(api.findLargerCopy).mockResolvedValue();
    mocked(api.confirmFoundArt).mockResolvedValue();
    mocked(api.choosePageImage).mockResolvedValue();
    mocked(api.artSources).mockResolvedValue([
      { source: "scryfall", copy: null, site: null, host: null, size: null, current: true },
    ]);
    mocked(api.saveArtFrom).mockRejectedValue(new Error("No art in Storybook"));
    mocked(api.openFoundPage).mockResolvedValue();
    mocked(api.listBoards).mockResolvedValue([]);
    mocked(api.createBoard).mockResolvedValue(hyrule);
    mocked(api.openBoard).mockResolvedValue(hyrule);
    mocked(api.deleteBoard).mockResolvedValue();
    mocked(api.editBoardRow).mockRejectedValue(new Error("No decks in Storybook"));
    mocked(api.creditBoardRow).mockRejectedValue(new Error("No decks in Storybook"));
    mocked(api.openBoardPage).mockResolvedValue();
    mocked(api.boardCredits).mockResolvedValue("");
    mocked(api.sendBoardToCardAnvil).mockResolvedValue({ outcome: "delivered", images: 1 });
    mocked(api.findThemedArt).mockResolvedValue();
    mocked(api.editBoard).mockRejectedValue(new Error("No decks in Storybook"));
    mocked(api.correctBoardCard).mockRejectedValue(new Error("No decks in Storybook"));
    mocked(api.searchBoardArt).mockResolvedValue([]);
    mocked(api.stopBoardSearch).mockResolvedValue();
    mocked(api.searchRowArt).mockResolvedValue({ art: [], from: 0, ended: false, trouble: [] });
    mocked(api.turnSafeSearchOn).mockResolvedValue();
    mocked(api.viewFoundArt).mockRejectedValue(new Error("No decks in Storybook"));
    mocked(api.pickFoundArt).mockRejectedValue(new Error("No decks in Storybook"));
    mocked(api.openFoundArt).mockResolvedValue();
    mocked(api.openBraveKeys).mockResolvedValue();
    // Saved art lives on disk, which Storybook can't read; show a local stand-in.
    mocked(convertFileSrc).mockReturnValue(PLACEHOLDER_ART);
    mocked(open).mockResolvedValue(null);
    mocked(check).mockResolvedValue(null);
    mocked(relaunch).mockResolvedValue();
    // The window as on Windows: the app's own title bar, not maximized.
    mocked(windowFrame).mockReturnValue("custom");
    mocked(minimizeWindow).mockResolvedValue();
    mocked(toggleMaximizeWindow).mockResolvedValue();
    mocked(closeWindow).mockResolvedValue();
    mocked(isWindowMaximized).mockResolvedValue(false);
    mocked(onWindowResized).mockResolvedValue(() => {});
    mocked(setMinWindowWidth).mockResolvedValue();

    // Every story starts from the app's initial state, with settings loaded
    // and no toasts left over from the story before.
    resetUi();
    useInput.persist.clearStorage();
    useInput.setState(useInput.getInitialState(), true);
    useRun.setState(useRun.getInitialState(), true);
    useCardAnvil.setState(useCardAnvil.getInitialState(), true);
    useLayout.setState(useLayout.getInitialState(), true);
    useThemed.setState(useThemed.getInitialState(), true);
    useThemedLayout.persist.clearStorage();
    useThemedLayout.setState(useThemedLayout.getInitialState(), true);
    useSettings.setState({ ...useSettings.getInitialState(), settings: defaultSettings }, true);
  },
};

export default preview;

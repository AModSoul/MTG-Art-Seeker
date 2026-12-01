import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, screen, userEvent, waitFor } from "storybook/test";

import { defaultSettings } from "@/__fixtures__/settings";
import { api } from "@/api";
import { useRun, useSettings } from "@/store";

import { TokensDialog } from "./TokensDialog";

const meta = {
  component: TokensDialog,
  beforeEach: () => {
    useSettings.setState({ settings: defaultSettings });
    useRun.setState({ runId: 3, running: true });
  },
} satisfies Meta<typeof TokensDialog>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Nothing to ask about: nothing shows. */
export const Closed: Story = {
  play: async () => {
    await expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  },
};

/** A few tokens, imported this once: the setting stays as it was. */
export const Import: Story = {
  beforeEach: () => {
    useRun.setState({
      tokens: [
        "Construct (TDOM) 14",
        "Soldier (TALA) 1",
        "Elspeth, Knight-Errant Emblem (TMED) G4",
      ],
    });
  },
  play: async () => {
    const dialog = await screen.findByRole("alertdialog", { name: "Found 3 related tokens" });
    await waitFor(() => expect(dialog).toBeVisible());
    await expect(screen.getByText("Elspeth, Knight-Errant Emblem (TMED) G4")).toBeVisible();
    await expect(screen.getByText("Import them now?")).toBeVisible();

    await userEvent.click(screen.getByRole("button", { name: "Import tokens" }));
    await waitFor(() => expect(api.importTokens).toHaveBeenCalledWith(3, true));
    await expect(useRun.getState().tokens).toBeNull();
    await expect(useSettings.getState().settings?.tokens).toBe("ask");
  },
};

/** One token, and "Don't ask again": never asked again, and never imported. */
export const NeverAgain: Story = {
  beforeEach: () => {
    useRun.setState({ tokens: ["Treasure (TSNC) 14"] });
  },
  play: async () => {
    await waitFor(() =>
      expect(screen.getByRole("alertdialog", { name: "Found 1 related token" })).toBeVisible(),
    );
    await expect(screen.getByText("Import it now?")).toBeVisible();
    await userEvent.click(screen.getByText("Don't ask again"));
    await expect(screen.getByRole("checkbox", { name: "Don't ask again" })).toBeChecked();

    await userEvent.click(screen.getByRole("button", { name: "Not now" }));
    await waitFor(() => expect(api.importTokens).toHaveBeenCalledWith(3, false));
    await expect(useSettings.getState().settings?.tokens).toBe("never");
  },
};

/** Ticked with Import: always imported from now on. */
export const AlwaysImport: Story = {
  beforeEach: () => {
    useRun.setState({ tokens: ["Treasure (TSNC) 14", "Map (TLCI) 15"] });
  },
  play: async () => {
    await waitFor(() =>
      expect(screen.getByRole("alertdialog", { name: "Found 2 related tokens" })).toBeVisible(),
    );
    await userEvent.click(screen.getByText("Don't ask again"));
    await userEvent.click(screen.getByRole("button", { name: "Import tokens" }));
    await waitFor(() => expect(api.importTokens).toHaveBeenCalledWith(3, true));
    await expect(useSettings.getState().settings?.tokens).toBe("always");
  },
};

/** A long list scrolls inside the dialog; Escape imports none, and asks next time. */
export const ManyTokens: Story = {
  beforeEach: () => {
    useRun.setState({
      tokens: Array.from({ length: 30 }, (_, i) => `Treasure (TSNC) ${i + 1}`),
    });
  },
  play: async () => {
    await waitFor(() =>
      expect(screen.getByRole("alertdialog", { name: "Found 30 related tokens" })).toBeVisible(),
    );
    await expect(screen.getByRole("button", { name: "Import tokens" })).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(api.importTokens).toHaveBeenCalledWith(3, false));
    await expect(useSettings.getState().settings?.tokens).toBe("ask");
  },
};

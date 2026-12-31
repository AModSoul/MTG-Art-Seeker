import { HStack } from "@chakra-ui/react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, screen, userEvent, waitFor } from "storybook/test";

import { PrintBadge } from "./PrintBadge";

const meta = {
  component: PrintBadge,
  args: { print: { dpi: 1409, quality: "good" } },
} satisfies Meta<typeof PrintBadge>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Each quality. What it means is a hover, or a Tab, away. */
export const Qualities: Story = {
  render: () => (
    <HStack>
      <PrintBadge print={{ dpi: 1409, quality: "good" }} />
      <PrintBadge print={{ dpi: 480, quality: "usable" }} />
      <PrintBadge print={{ dpi: 261, quality: "small" }} />
    </HStack>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Prints well, 1409 DPI")).toBeVisible();
    await expect(canvas.getByText("Usable, 480 DPI")).toBeVisible();
    await userEvent.hover(canvas.getByText("Small, 261 DPI"));
    const tip = await screen.findByRole("tooltip");
    await waitFor(() => expect(tip).toBeVisible());
    await expect(tip).toHaveTextContent(/^Blurry in a normal card's art box/);
  },
};

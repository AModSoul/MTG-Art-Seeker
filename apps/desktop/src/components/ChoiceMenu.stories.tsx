import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, screen, userEvent, waitFor } from "storybook/test";

import { SHAPES, type ShapeFilter } from "@/utils/foundArt";

import { ChoiceMenu } from "./ChoiceMenu";

const meta = {
  component: ChoiceMenu<ShapeFilter>,
  args: { size: "xs", label: "Shape", options: SHAPES, value: "any", onChange: () => {} },
  render: function Choosing(args) {
    const [value, setValue] = useState(args.value);
    return <ChoiceMenu {...args} value={value} onChange={setValue} />;
  },
} satisfies Meta<typeof ChoiceMenu<ShapeFilter>>;

export default meta;
type Story = StoryObj<typeof meta>;

/** The button says what's chosen, and the menu marks it. */
export const Default: Story = {
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Shape: Any shape" }));
    const wide = await screen.findByRole("menuitemradio", { name: /^Wide/ });
    await expect(screen.getByRole("menuitemradio", { name: "Any shape" })).toBeChecked();
    await userEvent.click(wide);
    const button = await canvas.findByRole("button", { name: "Shape: Wide" });
    await waitFor(() => expect(button).toHaveFocus());
  },
};

/** Saying what it chooses, where nothing else does. */
export const ShowsItsLabel: Story = {
  args: { showLabel: true },
};

/** In less room than its choice needs, which is cut short. */
export const Narrow: Story = {
  args: { showLabel: true, w: "24" },
};

export const Disabled: Story = {
  args: { disabled: true },
};

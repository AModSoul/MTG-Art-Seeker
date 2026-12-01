import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent } from "storybook/test";

import { Checkbox } from "./checkbox";

const meta = {
  component: Checkbox,
  args: { children: "Don't ask again", onCheckedChange: fn() },
} satisfies Meta<typeof Checkbox>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Named by its children, and ticked by a click on its label. */
export const Default: Story = {
  play: async ({ canvas, args }) => {
    const box = canvas.getByRole("checkbox", { name: "Don't ask again" });
    await expect(box).not.toBeChecked();
    await userEvent.click(canvas.getByText("Don't ask again"));
    await expect(box).toBeChecked();
    await expect(args.onCheckedChange).toHaveBeenLastCalledWith(
      expect.objectContaining({ checked: true }),
    );
  },
};

export const Checked: Story = { args: { defaultChecked: true } };

export const Small: Story = { args: { size: "sm" } };

export const Disabled: Story = { args: { disabled: true } };

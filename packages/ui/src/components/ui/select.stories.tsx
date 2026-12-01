import { createListCollection } from "@chakra-ui/react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, screen, userEvent, waitFor } from "storybook/test";

import { Field } from "./field";
import { SelectContent, SelectItem, SelectRoot, SelectTrigger, SelectValueText } from "./select";

const sources = createListCollection({
  items: [
    { value: "mtgpicsThenScryfall", label: "MTGPics, then Scryfall" },
    { value: "mtgpicsOnly", label: "MTGPics only" },
    { value: "scryfallOnly", label: "Scryfall only" },
  ],
});

/** A select over the sources, typed by their items. */
const SourceSelect = SelectRoot<(typeof sources.items)[number]>;

const meta = {
  component: SourceSelect,
  args: {
    collection: sources,
    defaultValue: ["mtgpicsThenScryfall"],
    onValueChange: fn(),
  },
  render: (args) => (
    <Field label="Where art comes from" maxW="sm">
      <SourceSelect {...args}>
        <SelectTrigger>
          <SelectValueText placeholder="Choose where art comes from" />
        </SelectTrigger>
        <SelectContent>
          {sources.items.map((item) => (
            <SelectItem key={item.value} item={item}>
              {item.label}
            </SelectItem>
          ))}
        </SelectContent>
      </SourceSelect>
    </Field>
  ),
} satisfies Meta<typeof SourceSelect>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Named by its field's label; picking an option shows it and reports it. */
export const Default: Story = {
  play: async ({ canvas, args }) => {
    const trigger = canvas.getByRole("combobox", { name: "Where art comes from" });
    await expect(trigger).toHaveTextContent("MTGPics, then Scryfall");

    await userEvent.click(trigger);
    // The list renders in a portal.
    const option = await screen.findByRole("option", { name: "Scryfall only" });
    await waitFor(() => expect(option).toBeVisible());
    await userEvent.click(option);

    await expect(args.onValueChange).toHaveBeenLastCalledWith(
      expect.objectContaining({ value: ["scryfallOnly"] }),
    );
    await waitFor(() => expect(trigger).toHaveTextContent("Scryfall only"));
  },
};

/** Nothing chosen yet: the placeholder shows. */
export const Empty: Story = { args: { defaultValue: [] } };

export const Disabled: Story = { args: { disabled: true } };

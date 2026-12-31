import { Center } from "@chakra-ui/react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fireEvent, fn, userEvent, waitFor } from "storybook/test";

import { Splitter, SplitterContext, SplitterPanel, SplitterResizeTrigger } from "./splitter";

const DEFAULT_SIZES = ["1fr", "240px"];

const meta = {
  component: Splitter,
  args: {
    panels: [
      { id: "preview", minSize: "160px" },
      { id: "list", minSize: "160px", resizeBehavior: "preserve-pixel-size" },
    ],
    defaultSize: DEFAULT_SIZES,
    onResizeEnd: fn(),
    h: "48",
    maxW: "2xl",
    borderWidth: "1px",
  },
  render: (args) => (
    <Splitter {...args}>
      <SplitterPanel id="preview">
        <Center h="full">Preview</Center>
      </SplitterPanel>
      <SplitterContext>
        {({ setSizes }) => (
          <SplitterResizeTrigger
            id="preview:list"
            aria-label="Resize the preview and the list"
            onDoubleClick={() => setSizes(DEFAULT_SIZES)}
          />
        )}
      </SplitterContext>
      <SplitterPanel id="list">
        <Center h="full">List</Center>
      </SplitterPanel>
    </Splitter>
  ),
} satisfies Meta<typeof Splitter>;

export default meta;
type Story = StoryObj<typeof meta>;

/** The line moves by the arrow keys too, stops where a panel would be too small, and goes back to
 * where it was when it's double-clicked. */
export const Default: Story = {
  play: async ({ canvas, args }) => {
    const line = canvas.getByRole("separator", { name: "Resize the preview and the list" });
    const width = () => canvas.getByText("List").getBoundingClientRect().width;
    await waitFor(() => expect(Math.abs(width() - 240)).toBeLessThan(2));
    line.focus();
    await userEvent.keyboard("{Shift>}{ArrowLeft}{/Shift}");
    await waitFor(() => expect(width()).toBeGreaterThan(290));
    await expect(args.onResizeEnd).toHaveBeenCalled();
    await userEvent.keyboard("{End}");
    await waitFor(() => expect(Math.abs(width() - 160)).toBeLessThan(2));
    // `userEvent` sends none once a press is prevented, as it is here. A browser does.
    await fireEvent.dblClick(line);
    await waitFor(() => expect(Math.abs(width() - 240)).toBeLessThan(2));
  },
};

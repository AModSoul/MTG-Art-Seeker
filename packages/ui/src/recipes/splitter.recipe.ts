import { defineSlotRecipe } from "@chakra-ui/react";
import { splitterAnatomy } from "@chakra-ui/react/anatomy";

/**
 * The line between two panels lights up under the pointer, and while it has the focus, to show
 * that it can be dragged. Emerald unless it names a palette.
 */
const lit = {
  "--splitter-border-color": "colors.colorPalette.border",
  "--splitter-thumb-color": "colors.colorPalette.subtle",
};

export const splitter = defineSlotRecipe({
  slots: splitterAnatomy.keys(),
  base: {
    resizeTrigger: {
      colorPalette: "emerald",
      "--splitter-thumb-color": "colors.bg.emphasized",
      "--splitter-handle-size": "sizes.9",
      // Above the panel after it, which would cover the half that overlaps it.
      zIndex: "docked",
      _hover: lit,
      _focus: lit,
      _dragging: { "--splitter-border-color": "colors.colorPalette.focusRing" },
    },
    resizeTriggerIndicator: { borderColor: "border.emphasized" },
  },
});

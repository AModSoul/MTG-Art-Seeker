import { Badge } from "@chakra-ui/react";

import type { PrintQuality } from "@/bindings/PrintQuality";
import type { PrintSize } from "@/bindings/PrintSize";
import { Tooltip } from "@mtg-art/ui/tooltip";

const QUALITY: Record<PrintQuality, { palette: string; label: string; tip: string }> = {
  good: {
    palette: "green",
    label: "Prints well",
    tip: "Sharp in a normal card's art box.",
  },
  usable: {
    palette: "yellow",
    label: "Usable",
    tip: "A little soft in a normal card's art box. A larger copy would print better.",
  },
  small: {
    palette: "orange",
    label: "Small",
    tip: "Blurry in a normal card's art box. Look for a larger copy, or enlarge it.",
  },
};

/** How a picture would print. */
export function PrintBadge({ print }: { print: PrintSize }) {
  const quality = QUALITY[print.quality];
  return (
    <Tooltip content={quality.tip}>
      <Badge colorPalette={quality.palette} variant="subtle" tabIndex={0}>
        {quality.label}, {print.dpi} DPI
      </Badge>
    </Tooltip>
  );
}

import { Splitter as ChakraSplitter } from "@chakra-ui/react";

export interface SplitterProps extends ChakraSplitter.RootProps {
  orientation?: "horizontal" | "vertical";
  ref?: React.Ref<HTMLDivElement>;
}

/**
 * Panels with a line between each two, for the user to drag. Name every panel in `panels`, with
 * its `minSize`, and put a `SplitterPanel` with that id in it and a `SplitterResizeTrigger`
 * named after the two it's between: `id="list:preview"`.
 *
 * A size can be given in pixels (`"320px"`), but `onResize` and `onResizeEnd` give each as a
 * percentage.
 */
export function Splitter({ ref, orientation = "horizontal", children, ...rest }: SplitterProps) {
  return (
    <ChakraSplitter.Root ref={ref} orientation={orientation} {...rest}>
      {children}
    </ChakraSplitter.Root>
  );
}

export function SplitterPanel({
  ref,
  ...props
}: ChakraSplitter.PanelProps & { ref?: React.Ref<HTMLDivElement> }) {
  return <ChakraSplitter.Panel ref={ref} {...props} />;
}

export interface SplitterResizeTriggerProps extends ChakraSplitter.ResizeTriggerProps {
  /** Says what it resizes, for assistive technology. */
  "aria-label": string;
  ref?: React.Ref<HTMLButtonElement>;
}

/** The line itself, with its handle. The arrow keys move it while it has the focus. */
export function SplitterResizeTrigger({ ref, ...props }: SplitterResizeTriggerProps) {
  return <ChakraSplitter.ResizeTrigger ref={ref} {...props} />;
}

export const SplitterRoot = ChakraSplitter.Root;
export const SplitterRootProvider = ChakraSplitter.RootProvider;
export const SplitterPropsProvider = ChakraSplitter.PropsProvider;
/** What the splitter can be told to do, such as `setSizes`. */
export const SplitterContext = ChakraSplitter.Context;

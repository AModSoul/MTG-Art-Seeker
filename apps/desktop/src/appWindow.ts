// The app's own window, whose title bar the app draws itself (see `AppHeader`): what frames
// it, and the calls the title bar's buttons make. Storybook and the screenshots stand in for
// this module, as they do for `api.ts`.

import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";

/** What frames the window: the app's own title bar on Windows and Linux, where the native one
 * is turned off; macOS's traffic lights over the header, which keeps the native one; or
 * nothing, in a browser. */
export type WindowFrame = "custom" | "mac" | "browser";

export function windowFrame(): WindowFrame {
  if (!isTauri()) return "browser";
  // Set by the Rust side as it opens the window (`open_main_window`), which knows the system
  // it was built for. Without it, the app's own buttons: a window with no way to close it is
  // worse than one with two.
  return Reflect.get(window, "__MTG_ART_WINDOW_FRAME__") === "mac" ? "mac" : "custom";
}

export const minimizeWindow = () => getCurrentWindow().minimize();
export const toggleMaximizeWindow = () => getCurrentWindow().toggleMaximize();
export const closeWindow = () => getCurrentWindow().close();
export const isWindowMaximized = () => getCurrentWindow().isMaximized();

/** Calls `handler` whenever the window is resized, by anything; resolves to a function that
 * stops it. */
export const onWindowResized = (handler: () => void) => getCurrentWindow().onResized(handler);

/** The window's smallest size, in logical pixels, as `tauri.conf.json` sets it. */
const MIN_WIDTH = 900;
const MIN_HEIGHT = 600;

/** Keeps the page at least `width` logical pixels wide, and never under the window's smallest
 * size, widening the window now if it's narrower (unless it's maximized or full screen). */
export async function setMinWindowWidth(width: number): Promise<void> {
  if (!isTauri()) return;
  const appWindow = getCurrentWindow();
  // A pixel to spare: the system sizes the window in whole physical pixels, and at 125% or
  // 150% rounding them can leave it a fraction of one narrower than asked, enough to make
  // the run table scroll sideways.
  const minWidth = Math.max(MIN_WIDTH, Math.ceil(width) + 1);
  const scale = await appWindow.scaleFactor();
  const inner = (await appWindow.innerSize()).toLogical(scale);
  // With the native title bar off (`windowFrame`), Windows keeps the window's resize borders
  // and shadow around the page, unseen, and holds the whole window, those borders and all, to
  // its smallest size when it's dragged smaller; so the page could get narrower than asked,
  // by as much as they are. They're added on. macOS's native frame is already allowed for.
  const outer = (await appWindow.outerSize()).toLogical(scale);
  const borders =
    windowFrame() === "custom"
      ? {
          width: Math.max(0, outer.width - inner.width),
          height: Math.max(0, outer.height - inner.height),
        }
      : { width: 0, height: 0 };
  // Both: a constraint left out is taken off.
  await appWindow.setSizeConstraints({
    minWidth: Math.ceil(minWidth + borders.width),
    minHeight: Math.ceil(MIN_HEIGHT + borders.height),
  });
  if ((await appWindow.isMaximized()) || (await appWindow.isFullscreen())) return;
  // `setSize` sizes the page itself, allowing for the borders on its own.
  if (inner.width < minWidth) await appWindow.setSize(new LogicalSize(minWidth, inner.height));
}

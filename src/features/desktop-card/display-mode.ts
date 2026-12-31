import { isTauri } from "@tauri-apps/api/core";
import type { DesktopCardSettings } from "../spectrum/model";

// Keep the saved mode portable. The macOS host renders the original card.
export const supportsIsland = !isTauri() || /Windows/i.test(navigator.userAgent);
export const usesIsland = (card: DesktopCardSettings) =>
  supportsIsland && card.displayMode === "island";

export const showsDesktopCard = (card: DesktopCardSettings) =>
  card.enabled && !usesIsland(card);

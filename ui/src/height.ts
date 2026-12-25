// The settings window's height, which the user can change and which is kept for the next time.

/// The window's fixed width (`windows.rs`).
export const WIDTH = 780;
/// Shows every section whole except the sound lists and an open licence.
export const DEFAULT_HEIGHT = 720;
/// The least the user can shrink it to (`windows.rs`).
export const MIN_HEIGHT = 480;
/// Room for a title bar and a little air around the window.
const SCREEN_MARGIN = 60;

/// The page height to open with: the user's own (`saved`, as stored), else the default, and never more than
/// the screen leaves once its bars are taken off (`available`).
export function openingHeight(saved: string | null, available: number): number {
  const wanted = Number(saved) || DEFAULT_HEIGHT;
  return Math.round(Math.max(MIN_HEIGHT, Math.min(wanted, available - SCREEN_MARGIN)));
}

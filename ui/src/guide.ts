// The welcome guide's order of steps, apart from the page so it can be tested.

/// The steps the app remembers across a restart (`GuideStep` in settings.rs), then the last page.
export type Step = "welcome" | "model" | "permission" | "try" | "notify" | "ready";

export interface Situation {
  /// The step kept by the app; null when the guide is over, or for an app older than it.
  saved: Step | null;
  /// Only macOS asks permission to read the screen, and to show notifications.
  asksPermission: boolean;
  permitted: boolean;
  modelReady: boolean;
  downloading: boolean;
  /// A stopped download left files to continue from.
  partial: boolean;
}

export const steps = (asksPermission: boolean): Step[] =>
  asksPermission ? ["welcome", "model", "permission", "try", "notify", "ready"] : ["welcome", "model", "try", "ready"];

/// Whether a download the restart cut short must go on by itself: the user had started it and moved on.
export const mustResumeDownload = (s: Situation): boolean =>
  (s.saved === "permission" || s.saved === "try") && !s.modelReady && !s.downloading && s.partial;

/// The step to open on: the saved one, moved on when a restart has just settled the permission, and back to
/// the model when nothing is there or on its way.
export function firstStep(s: Situation): Step {
  // The guide was over: it is shown again on request, or because the model has gone.
  if (s.saved === null) return s.modelReady || s.downloading ? "welcome" : "model";
  if (s.saved === "welcome" || s.saved === "model" || s.saved === "notify") return s.saved;
  if (!s.modelReady && !s.downloading && !s.partial) return "model";
  return s.saved === "permission" && (s.permitted || !s.asksPermission) ? "try" : s.saved;
}

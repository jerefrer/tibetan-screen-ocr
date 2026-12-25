// The capture shortcut, shown as keys with a "Change…" button. The guide and the settings share it.
import { invoke, isLinux, listen, shortcutKeys, t } from "./i18n";

/// Who sets the keys: "app" (recorded here), "portal" (the desktop picks them and reports them) or "system"
/// (the user binds `capture_command` in the desktop's keyboard settings).
export type Support = "app" | "portal" | "system";

const NAMED: Record<string, string> = {
  Space: "Space",
  Enter: "Enter",
  Tab: "Tab",
  ArrowUp: "Up",
  ArrowDown: "Down",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  Backspace: "Backspace",
  Minus: "-",
  Equal: "=",
  Comma: ",",
  Period: ".",
  Slash: "/",
  Semicolon: ";",
  Quote: "'",
  Backslash: "\\",
  BracketLeft: "[",
  BracketRight: "]",
  Backquote: "`",
};

type Press = Pick<KeyboardEvent, "code" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey">;

/// The accelerator for a key press; null while only modifiers are down (or for a key it cannot name), and
/// "bare" without ⌘, ⌃ or ⌥: such keys would steal ordinary typing everywhere.
export function acceleratorFrom(e: Press): string | null {
  const plain = /^(?:Key([A-Z])|Digit([0-9])|(F(?:[1-9]|1[0-9]|2[0-4])))$/.exec(e.code);
  const key = plain ? (plain[1] ?? plain[2] ?? plain[3]) : NAMED[e.code];
  if (!key) return null;
  if (!e.metaKey && !e.ctrlKey && !e.altKey) return "bare";
  const mods = [e.metaKey && "Command", e.ctrlKey && "Control", e.altKey && "Alt", e.shiftKey && "Shift"];
  return [...mods.filter(Boolean), key].join("+");
}

export function keycaps(keys: string[]): HTMLElement[] {
  return keys.map((k) => {
    const kbd = document.createElement("kbd");
    kbd.textContent = k;
    return kbd;
  });
}

interface Elements {
  keys: HTMLElement;
  change: HTMLButtonElement;
  /// Explains what to do, when there is something to do.
  note: HTMLElement;
  /// The command to bind under "system".
  command: HTMLElement;
}

export class ShortcutField {
  support: Support = "app";
  recording = false;
  private portalTrigger: string | null = null;
  private stop: (() => void) | null = null;

  constructor(
    private el: Elements,
    private accelerator: () => string,
    private save: (accelerator: string) => Promise<void>,
    private changed: () => void = () => {},
  ) {}

  /// The keys to press now, as this OS writes them; empty when there are none yet.
  keys(): string[] {
    if (this.support === "system") return [];
    if (this.support === "portal") return this.portalTrigger ? this.portalTrigger.split("+") : [];
    return shortcutKeys(this.accelerator());
  }

  async start(): Promise<void> {
    // Listening first, so a change between the two reads is not lost.
    if (isLinux) await listen("portal-trigger", () => void this.refresh());
    this.el.change.textContent = t("shortcut.change");
    this.el.change.addEventListener("click", () => (this.recording ? this.finish() : this.record()));
    await this.refresh();
  }

  /// Ask again how this desktop lets the app have a shortcut: a refused bind turns "portal" into "system".
  private async refresh(): Promise<void> {
    this.support = await invoke<Support>("shortcut_support");
    this.portalTrigger = this.support === "portal" ? await invoke<string | null>("portal_shortcut") : null;
    if (this.support === "system") this.el.command.textContent = await invoke<string>("capture_command");
    this.show();
    this.changed();
  }

  show(): void {
    if (this.recording) return;
    const keys = this.keys();
    this.el.keys.classList.remove("recording");
    this.el.keys.replaceChildren(...keycaps(keys));
    this.el.keys.hidden = keys.length === 0;
    this.el.change.hidden = this.support !== "app";
    this.el.command.hidden = this.support !== "system";
    if (this.support === "system") this.say(t("settings.shortcut_system_hint"));
    else if (this.support === "portal") this.say(t(keys.length ? "settings.shortcut_portal_hint" : "settings.shortcut_portal_pending"));
    else this.say("");
  }

  private say(text: string, isError = false): void {
    this.el.note.textContent = text;
    this.el.note.hidden = text === "";
    this.el.note.classList.toggle("error", isError);
  }

  private record(): void {
    this.recording = true;
    this.say("");
    this.el.keys.classList.add("recording");
    this.el.keys.textContent = t("shortcut.recording");
    this.el.change.textContent = t("shortcut.cancel");
    this.changed();
    // The live shortcut must not start a capture while the user presses it to record it.
    void invoke("pause_shortcut");
    const onKey = (e: KeyboardEvent): void => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") return this.finish();
      const accel = acceleratorFrom(e);
      if (accel === "bare") this.say(t("settings.shortcut_needs_modifier"), true);
      else if (accel) this.finish(accel);
    };
    const onBlur = (): void => this.finish();
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("blur", onBlur);
    this.stop = () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("blur", onBlur);
    };
  }

  private finish(accel?: string): void {
    this.stop?.();
    this.stop = null;
    this.recording = false;
    this.el.change.textContent = t("shortcut.change");
    this.show();
    this.changed();
    void (async () => {
      await invoke("resume_shortcut");
      if (!accel) return;
      try {
        await this.save(accel);
        this.show();
        this.changed();
      } catch (e) {
        this.show();
        this.say(t("shortcut.save_failed", { message: String(e) }), true);
      }
    })();
  }
}

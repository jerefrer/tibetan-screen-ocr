import { formatBytes, invoke, listen, loadLocale, prettyShortcut, t } from "./i18n";

interface Settings {
  shortcut: string;
  idle_minutes: number | null;
  wylie: boolean;
  join_lines: boolean;
  start_at_login: boolean;
  check_updates: boolean;
  model_manifest_url: string | null;
}
interface ModelStatus {
  version: string | null;
  bytes: number;
  path: string;
}
interface Progress {
  downloaded: number;
  total: number;
  state: "running" | "paused" | "verifying" | "done" | "error";
  message: string | null;
}

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

let current: Settings;

function show(s: Settings): void {
  $<HTMLInputElement>("shortcut").value = prettyShortcut(s.shortcut);
  $<HTMLSelectElement>("idle").value = s.idle_minutes === null ? "never" : String(s.idle_minutes);
  $<HTMLSelectElement>("format").value = s.wylie ? "wylie" : "unicode";
  // "Keep line breaks" is the opposite of joining lines.
  $<HTMLInputElement>("keep-lines").checked = !s.join_lines;
  $<HTMLInputElement>("start-at-login").checked = s.start_at_login;
  $<HTMLInputElement>("check-updates").checked = s.check_updates;
}

function say(text: string, isError: boolean): void {
  const m = $("message");
  m.textContent = text;
  m.classList.toggle("error", isError);
  m.classList.toggle("muted", !isError);
}

/// Send the new settings; on refusal put the window back on what the app really uses.
async function save(next: Settings): Promise<void> {
  try {
    await invoke("save_settings", { settings: next });
    current = next;
    say(t("settings.saved"), false);
  } catch (e) {
    say(t("settings.save_failed", { message: String(e) }), true);
  }
  show(current);
}

function acceleratorFrom(e: KeyboardEvent): string | null {
  const named: Record<string, string> = {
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
  let key: string | undefined;
  if (/^Key[A-Z]$/.test(e.code)) key = e.code.slice(3);
  else if (/^Digit[0-9]$/.test(e.code)) key = e.code.slice(5);
  else if (/^F([1-9]|1[0-9]|2[0-4])$/.test(e.code)) key = e.code;
  else key = named[e.code];
  if (!key) return null;
  const mods: string[] = [];
  if (e.metaKey) mods.push("Command");
  if (e.ctrlKey) mods.push("Control");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  // A bare key or Shift+key would steal ordinary typing everywhere.
  if (!mods.some((m) => m !== "Shift")) {
    say(t("settings.shortcut_needs_modifier"), true);
    return "";
  }
  return [...mods, key].join("+");
}

function wireShortcut(): void {
  const field = $<HTMLInputElement>("shortcut");
  field.addEventListener("focus", () => {
    field.value = t("settings.shortcut_recording");
    // The live shortcut must not start a capture while the user presses it to record it.
    void invoke("pause_shortcut");
  });
  field.addEventListener("blur", () => {
    void invoke("resume_shortcut");
    show(current);
  });
  field.addEventListener("keydown", (e) => {
    e.preventDefault();
    if (e.key === "Escape") {
      field.blur();
      return;
    }
    const accel = acceleratorFrom(e);
    if (accel) {
      field.blur();
      void save({ ...current, shortcut: accel });
    }
  });
}

function wireControls(): void {
  $("idle").addEventListener("change", (e) => {
    const v = (e.target as HTMLSelectElement).value;
    void save({ ...current, idle_minutes: v === "never" ? null : Number(v) });
  });
  $("format").addEventListener("change", (e) => {
    void save({ ...current, wylie: (e.target as HTMLSelectElement).value === "wylie" });
  });
  $("keep-lines").addEventListener("change", (e) => {
    void save({ ...current, join_lines: !(e.target as HTMLInputElement).checked });
  });
  $("start-at-login").addEventListener("change", (e) => {
    void save({ ...current, start_at_login: (e.target as HTMLInputElement).checked });
  });
  $("check-updates").addEventListener("change", (e) => {
    void save({ ...current, check_updates: (e.target as HTMLInputElement).checked });
  });
}

async function showModel(): Promise<void> {
  const m = await invoke<ModelStatus>("model_status");
  $("model-version").textContent =
    m.bytes === 0
      ? t("settings.model_none")
      : m.version
        ? t("settings.model_version", { version: m.version })
        : t("settings.model_manual");
  $("model-size").textContent = m.bytes > 0 ? t("settings.model_size", { size: formatBytes(m.bytes) }) : "";
  $("model-path").textContent = t("settings.model_path", { path: m.path });
}

function showProgress(p: Progress): void {
  const bar = $<HTMLProgressElement>("bar");
  const status = $("model-status");
  const busy = p.state === "running" || p.state === "verifying";
  bar.hidden = !busy;
  status.hidden = false;
  status.classList.toggle("error", p.state === "error");
  if (p.total > 0) {
    bar.max = p.total;
    bar.value = p.downloaded;
  }
  $<HTMLButtonElement>("redownload").hidden = busy;
  $("pause").hidden = p.state !== "running";
  const amounts = { done: formatBytes(p.downloaded), total: formatBytes(p.total) };
  if (p.state === "running") status.textContent = t("first_run.progress", amounts);
  else if (p.state === "verifying") status.textContent = t("first_run.verifying");
  else if (p.state === "paused") {
    status.textContent = t("first_run.paused", amounts);
    $("redownload").textContent = t("first_run.resume");
  } else if (p.state === "error") status.textContent = t("first_run.error", { message: p.message ?? "" });
  else {
    status.textContent = t("first_run.model_ready");
    $("redownload").textContent = t("settings.redownload");
    void showModel();
  }
}

async function main(): Promise<void> {
  await loadLocale();
  current = await invoke<Settings>("get_settings");
  show(current);
  wireShortcut();
  wireControls();
  await showModel();
  await listen<Progress>("download-progress", showProgress);
  // The tray menu changes format and line breaks behind this window's back.
  await listen<Settings>("settings-changed", (s) => {
    current = s;
    if (document.activeElement !== $("shortcut")) show(s);
  });
  $("redownload").addEventListener("click", () => {
    invoke("start_download").catch((e) =>
      showProgress({ downloaded: 0, total: 0, state: "error", message: String(e) }),
    );
  });
  $("pause").addEventListener("click", () => void invoke("pause_download"));
}

void main();

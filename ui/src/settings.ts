import { formatBytes, invoke, invokeRaw, isLinux, listen, loadLocale, prettyShortcut, revealWindow, t } from "./i18n";

interface Settings {
  shortcut: string;
  idle_minutes: number | null;
  wylie: boolean;
  join_lines: boolean;
  start_at_login: boolean;
  check_updates: boolean;
  auto_install: boolean;
  model_manifest_url: string | null;
  feedback: "notification" | "sound" | "both";
  success_sound: string | null;
  failure_sound: string | null;
}
interface Sound {
  id: string;
  label: string;
  kind: "app" | "custom" | "system";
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

/// How the capture shortcut is set: "app" (the recorder below), "portal" (the desktop picks the keys and
/// reports them) or "system" (the user binds `capture_command` in the desktop's keyboard settings).
let support: "app" | "portal" | "system" = "app";
/// The keys the desktop reports under "portal"; null until it has bound them.
let portalTrigger: string | null = null;

let sounds: Sound[] = [];

type SoundEvent = "success" | "failure";
const SOUND_FIELD = { success: "success_sound", failure: "failure_sound" } as const;
/// The list whose "Custom sound…" button opened the file picker: the imported sound is picked there.
let importingFor: SoundEvent = "success";

const PLAY_ICON = '<svg aria-hidden="true" viewBox="0 0 24 24"><path d="M6 4 21 12 6 20z"/></svg>';
const PLUS_ICON = '<svg aria-hidden="true" viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></svg>';

function chip(label: string, checked: boolean, withIcon: boolean): HTMLButtonElement {
  const b = document.createElement("button");
  b.type = "button";
  b.className = "chip";
  b.setAttribute("role", "radio");
  b.setAttribute("aria-checked", String(checked));
  b.tabIndex = checked ? 0 : -1;
  if (withIcon) b.insertAdjacentHTML("afterbegin", PLAY_ICON);
  b.append(label);
  return b;
}

/// One event's sound buttons: the app's, the user's, the system's, "None", then "Custom sound…". A click
/// plays the sound and picks it. The user's own sounds get a remove button.
function renderSounds(event: SoundEvent, selected: string | null, disabled: boolean): void {
  const box = $(`${event}-sounds`);
  const known = selected === null || sounds.some((s) => s.id === selected);
  // A sound this Mac does not have (any more) plays nothing, so it shows as "None".
  const current = known ? selected : null;
  const items: HTMLElement[] = sounds.map((s) => {
    const b = chip(s.label, s.id === current, true);
    b.addEventListener("click", () => pickSound(event, s.id));
    if (s.kind !== "custom") return b;
    const wrap = document.createElement("span");
    wrap.className = "chip-wrap";
    const remove = document.createElement("button");
    remove.type = "button";
    remove.className = "chip-remove";
    remove.textContent = "×";
    remove.setAttribute("aria-label", t("settings.remove_sound", { name: s.label }));
    remove.addEventListener("click", () => void removeSound(s.id));
    wrap.append(b, remove);
    return wrap;
  });
  const none = chip(t("settings.sound_none"), current === null, false);
  none.addEventListener("click", () => pickSound(event, null));
  const add = document.createElement("button");
  add.type = "button";
  add.className = "chip chip-add";
  add.insertAdjacentHTML("afterbegin", PLUS_ICON);
  add.append(t("settings.custom_sound"));
  add.addEventListener("click", () => {
    importingFor = event;
    $<HTMLInputElement>("sound-file").click();
  });
  box.replaceChildren(...items, none, add);
  box.classList.toggle("disabled", disabled);
  box.querySelectorAll("button").forEach((b) => (b.disabled = disabled));
}

function pickSound(event: SoundEvent, id: string | null): void {
  if (id) void invoke("preview_sound", { id });
  void save({ ...current, [SOUND_FIELD[event]]: id });
}

/// Arrow keys move between the sound buttons of one list, as in any radio group.
function wireChipKeys(box: HTMLElement): void {
  box.addEventListener("keydown", (e) => {
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (!step) return;
    const radios = Array.from(box.querySelectorAll<HTMLButtonElement>('[role="radio"]'));
    const at = radios.indexOf(document.activeElement as HTMLButtonElement);
    if (at < 0) return;
    e.preventDefault();
    radios[(at + step + radios.length) % radios.length].focus();
  });
}

function soundSay(text: string | null): void {
  const m = $("sound-message");
  m.textContent = text ?? "";
  m.hidden = text === null;
}

/// The app refuses larger files; checked here too so a long recording is not sent across for nothing.
const MAX_SOUND_BYTES = 5 * 1024 * 1024;

async function importSound(file: File): Promise<void> {
  soundSay(null);
  if (file.size > MAX_SOUND_BYTES) {
    soundSay(t("sound.import_too_large"));
    return;
  }
  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    const added = await invokeRaw<Sound>("add_custom_sound", bytes, {
      "x-file-name": encodeURIComponent(file.name),
    });
    sounds = await invoke<Sound[]>("list_sounds");
    pickSound(importingFor, added.id);
  } catch (e) {
    soundSay(String(e));
  }
}

async function removeSound(id: string): Promise<void> {
  soundSay(null);
  try {
    current = await invoke<Settings>("remove_custom_sound", { id });
    sounds = await invoke<Sound[]>("list_sounds");
    show(current);
  } catch (e) {
    soundSay(String(e));
  }
}

function showShortcut(s: Settings): void {
  const field = $<HTMLInputElement>("shortcut");
  field.hidden = support === "system";
  field.value =
    support === "portal" ? (portalTrigger ?? t("settings.shortcut_portal_pending")) : prettyShortcut(s.shortcut);
}

/// Read how this desktop lets the app have a shortcut and show the matching hint, command and keys. Runs
/// again when the desktop's answer changes: a refused bind turns "portal" into "system".
async function refreshShortcut(): Promise<void> {
  support = await invoke<typeof support>("shortcut_support");
  portalTrigger = support === "portal" ? await invoke<string | null>("portal_shortcut") : null;
  const hint = { app: "settings.shortcut_hint", portal: "settings.shortcut_portal_hint", system: "settings.shortcut_system_hint" };
  $("shortcut-hint").textContent = t(hint[support]);
  const command = $("shortcut-command");
  command.hidden = support !== "system";
  if (support === "system") command.textContent = await invoke<string>("capture_command");
  if (current) showShortcut(current);
}

async function setupShortcut(): Promise<void> {
  // Listening first, so a change between the two reads is not lost.
  if (isLinux) await listen("portal-trigger", () => void refreshShortcut());
  await refreshShortcut();
}

function show(s: Settings): void {
  showShortcut(s);
  $<HTMLSelectElement>("idle").value = s.idle_minutes === null ? "never" : String(s.idle_minutes);
  $<HTMLInputElement>(s.wylie ? "format-wylie" : "format-unicode").checked = true;
  // "Keep line breaks" is the opposite of joining lines.
  $<HTMLInputElement>("keep-lines").checked = !s.join_lines;
  $<HTMLInputElement>("start-at-login").checked = s.start_at_login;
  $<HTMLInputElement>("check-updates").checked = s.check_updates;
  // Automatic installs need the automatic checks that find the updates.
  $<HTMLInputElement>("auto-install").checked = s.check_updates && s.auto_install;
  $<HTMLInputElement>("auto-install").disabled = !s.check_updates;
  const notify = s.feedback !== "sound";
  const sound = s.feedback !== "notification";
  $<HTMLInputElement>("notify").checked = notify;
  $<HTMLInputElement>("sound").checked = sound;
  // One of the two stays on: the switch that is the last one on cannot be turned off.
  $<HTMLInputElement>("notify").disabled = !sound;
  $<HTMLInputElement>("sound").disabled = !notify;
  renderSounds("success", s.success_sound, !sound);
  renderSounds("failure", s.failure_sound, !sound);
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
    say("", false);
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
  // Under "portal" the field only shows what the desktop reports: there is nothing to record.
  if (support !== "app") return;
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
  for (const id of ["format-unicode", "format-wylie"]) {
    $(id).addEventListener("change", (e) => {
      void save({ ...current, wylie: (e.target as HTMLInputElement).value === "wylie" });
    });
  }
  $("keep-lines").addEventListener("change", (e) => {
    void save({ ...current, join_lines: !(e.target as HTMLInputElement).checked });
  });
  $("start-at-login").addEventListener("change", (e) => {
    void save({ ...current, start_at_login: (e.target as HTMLInputElement).checked });
  });
  $("check-updates").addEventListener("change", (e) => {
    void save({ ...current, check_updates: (e.target as HTMLInputElement).checked });
  });
  $("auto-install").addEventListener("change", (e) => {
    void save({ ...current, auto_install: (e.target as HTMLInputElement).checked });
  });
  const feedbackFrom = (notify: boolean, sound: boolean): Settings["feedback"] =>
    notify && sound ? "both" : sound ? "sound" : "notification";
  for (const id of ["notify", "sound"]) {
    $(id).addEventListener("change", () => {
      const notify = $<HTMLInputElement>("notify").checked;
      const sound = $<HTMLInputElement>("sound").checked;
      void save({ ...current, feedback: feedbackFrom(notify, sound) });
    });
  }
  wireChipKeys($("success-sounds"));
  wireChipKeys($("failure-sounds"));
  const picker = $<HTMLInputElement>("sound-file");
  // The formats this OS's player plays (WAV only on Windows).
  void invoke<string[]>("importable_sound_formats").then((formats) => {
    picker.accept = formats.map((f) => `.${f}`).join(",");
  });
  picker.addEventListener("change", () => {
    const file = picker.files?.[0];
    picker.value = "";
    if (file) void importSound(file);
  });
}

/// Show one section; the choice is kept for the next time the window opens.
function showPane(name: string): void {
  const panes = ["general", "capture", "feedback", "engine", "model"];
  const pane = panes.includes(name) ? name : "general";
  for (const p of panes) $(`pane-${p}`).hidden = p !== pane;
  document.querySelectorAll<HTMLButtonElement>(".nav-item").forEach((b) => {
    const on = b.dataset.pane === pane;
    b.classList.toggle("selected", on);
    if (on) b.setAttribute("aria-current", "page");
    else b.removeAttribute("aria-current");
  });
  localStorage.setItem("settings-pane", pane);
}

function wireNav(): void {
  document.querySelectorAll<HTMLButtonElement>(".nav-item").forEach((b) => {
    b.addEventListener("click", () => showPane(b.dataset.pane ?? "general"));
  });
  showPane(localStorage.getItem("settings-pane") ?? "general");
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
  wireNav();
  $("version").textContent = t("about.version", { version: await invoke<string>("app_version") });
  sounds = await invoke<Sound[]>("list_sounds");
  current = await invoke<Settings>("get_settings");
  await setupShortcut();
  show(current);
  wireShortcut();
  wireControls();
  await showModel();
  await revealWindow();
  await listen<Progress>("download-progress", showProgress);
  // The tray menu and the update window change settings behind this window's back.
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

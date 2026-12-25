import { SAMPLE, lockup } from "./brand";
import { WIDTH, openingHeight } from "./height";
import { centerWindow, fitWindowToPage, formatBytes, invoke, invokeRaw, isMac, listen, loadLocale, revealWindow, t } from "./i18n";
import { ShortcutField } from "./shortcut";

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
  theme: "system" | "light" | "dark";
  app_icon: "both" | "dock" | "menu_bar";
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
  downloading: boolean;
  partial: boolean;
}
type UpdateStatus =
  | { state: "idle" | "checking" | "failed" }
  | { state: "downloading" | "ready"; version: string }
  | { state: "up-to-date" };
interface Progress {
  downloaded: number;
  total: number;
  state: "running" | "paused" | "verifying" | "done" | "error";
  message: string | null;
}

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

let current: Settings;

let shortcut: ShortcutField;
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

/// What the current choices would paste, under the text it was read from.
function showPreview(s: Settings): void {
  const paste = $("preview-paste");
  paste.className = s.wylie ? "wylie" : "tib";
  paste.lang = "bo";
  // Joined Tibetan lines need no space after the tsheg; Wylie words do.
  paste.textContent = SAMPLE[s.wylie ? "wylie" : "unicode"].join(s.join_lines ? (s.wylie ? " " : "") : "\n");
  $("banner").classList.toggle("off", s.feedback === "sound");
  $("banner-text").textContent = t("notify.copied", { preview: SAMPLE[s.wylie ? "wylie" : "unicode"][0] });
}

function show(s: Settings): void {
  shortcut.show();
  showPreview(s);
  $<HTMLInputElement>(`theme-${s.theme}`).checked = true;
  $<HTMLInputElement>(`app-icon-${s.app_icon}`).checked = true;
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
  $("app-icon-group").hidden = !isMac;
  for (const app_icon of ["dock", "menu_bar", "both"] as const) {
    $(`app-icon-${app_icon}`).addEventListener("change", () => void save({ ...current, app_icon }));
  }
  for (const theme of ["system", "light", "dark"] as const) {
    $(`theme-${theme}`).addEventListener("change", () => void save({ ...current, theme }));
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
  const panes = ["general", "capture", "feedback", "model", "about"];
  const pane = panes.includes(name) ? name : "general";
  for (const p of panes) $(`pane-${p}`).hidden = p !== pane;
  document.querySelectorAll<HTMLButtonElement>(".nav-item").forEach((b) => {
    const on = b.dataset.pane === pane;
    b.classList.toggle("selected", on);
    if (on) b.setAttribute("aria-current", "page");
    else b.removeAttribute("aria-current");
  });
  document.querySelector(".content")!.scrollTop = 0;
  // About is looked at in passing: the window reopens on the last section that sets something.
  if (pane !== "about") localStorage.setItem("settings-pane", pane);
}

function wireNav(): void {
  document.querySelectorAll<HTMLButtonElement>(".nav-item").forEach((b) => {
    b.addEventListener("click", () => showPane(b.dataset.pane ?? "general"));
  });
  showPane(localStorage.getItem("settings-pane") ?? "general");
}

/// Give the window its height before it is shown, then keep the one the user drags it to.
async function restoreHeight(): Promise<void> {
  const height = openingHeight(localStorage.getItem("settings-height"), screen.availHeight);
  await fitWindowToPage(WIDTH, height);
  await centerWindow();
  let dragged = false;
  window.addEventListener("resize", () => {
    // Our own resize ends here too: a height cut down to a small screen is not the user's choice.
    dragged ||= Math.abs(window.innerHeight - height) > 1;
    if (dragged) localStorage.setItem("settings-height", String(window.innerHeight));
  });
}

async function showModel(): Promise<void> {
  const m = await invoke<ModelStatus>("model_status");
  const version = m.version ? t("settings.model_version", { version: m.version }) : t("settings.model_manual");
  $("model-version").textContent =
    m.bytes === 0 ? t("settings.model_none") : `${version}, ${t("settings.model_size", { size: formatBytes(m.bytes) })}`;
  $("model-path").textContent = m.path;
  $("delete-hint").textContent = t("settings.delete_model_hint", { size: formatBytes(m.bytes) });
  showModelButtons(m);
}

/// "Download" without a model the app downloaded itself, "Delete…" with one.
function showModelButtons(m: ModelStatus): void {
  const ours = m.version !== null;
  $("download").textContent = t(m.partial ? "first_run.resume" : "first_run.download");
  $("download").hidden = ours || m.downloading;
  $("delete-model").hidden = !ours || m.downloading;
  askToDelete(false);
}

/// Show the question under the model, or take it away.
function askToDelete(on: boolean): void {
  $("delete-ask").hidden = !on;
  $<HTMLButtonElement>("delete-model").disabled = on;
  if (on) $("delete-cancel").focus();
}

function modelSay(text: string | null, isError: boolean): void {
  const status = $("model-status");
  status.hidden = text === null;
  status.textContent = text ?? "";
  status.classList.toggle("error", isError);
}

async function deleteModel(): Promise<void> {
  const buttons = [$<HTMLButtonElement>("delete-cancel"), $<HTMLButtonElement>("delete-confirm")];
  buttons.forEach((b) => (b.disabled = true));
  let refusal: string | null = null;
  try {
    await invoke("delete_model");
  } catch (e) {
    refusal = String(e);
  }
  buttons.forEach((b) => (b.disabled = false));
  await showModel();
  modelSay(refusal, true);
}

function wireModel(): void {
  $("download").addEventListener("click", () => {
    invoke("start_download").catch((e) =>
      showProgress({ downloaded: 0, total: 0, state: "error", message: String(e) }),
    );
  });
  $("pause").addEventListener("click", () => void invoke("pause_download"));
  $("show-folder").addEventListener("click", () => void invoke("open_model_folder"));
  $("delete-model").addEventListener("click", () => {
    modelSay(null, false);
    askToDelete(true);
  });
  $("delete-cancel").addEventListener("click", () => {
    askToDelete(false);
    $("delete-model").focus();
  });
  $("delete-ask").addEventListener("keydown", (e) => {
    if (e.key === "Escape") $("delete-cancel").click();
  });
  $("delete-confirm").addEventListener("click", () => void deleteModel());
}

function showUpdateStatus(s: UpdateStatus): void {
  $("update-state").textContent =
    s.state === "up-to-date"
      ? t("update.up_to_date")
      : s.state === "ready"
        ? t("update.ready", { version: s.version })
        : s.state === "downloading"
          ? t("update.downloading", { version: s.version })
          : "";
}

async function showAbout(): Promise<void> {
  $("lockup").replaceWith(lockup());
  const licences = await invoke<Record<"llama" | "model" | "fonts", string>>("licences");
  for (const name of ["llama", "model", "fonts"] as const) $(`licence-${name}`).textContent = licences[name];
  $("open-bdrc").addEventListener("click", () => void invoke("open_bdrc"));
  // The webview has no opener of its own: the app opens the page in the browser.
  $("show-logs").addEventListener("click", () => void invoke("open_log_folder"));
  $("open-repository").addEventListener("click", () => void invoke("open_repository"));
}

function showProgress(p: Progress): void {
  const bar = $<HTMLProgressElement>("bar");
  const busy = p.state === "running" || p.state === "verifying";
  bar.hidden = !busy;
  if (p.total > 0) {
    bar.max = p.total;
    bar.value = p.downloaded;
  }
  $("download").hidden = busy;
  if (busy) $("delete-model").hidden = true;
  $("pause").hidden = p.state !== "running";
  const amounts = { done: formatBytes(p.downloaded), total: formatBytes(p.total) };
  if (p.state === "running") modelSay(t("first_run.progress", amounts), false);
  else if (p.state === "verifying") modelSay(t("first_run.verifying"), false);
  else if (p.state === "paused") modelSay(t("first_run.paused", amounts), false);
  else if (p.state === "error") modelSay(t("first_run.error", { message: p.message ?? "" }), true);
  else modelSay(t("first_run.model_ready"), false);
  // Which button comes next depends on what is on the disk now.
  if (!busy) void showModel();
}

async function main(): Promise<void> {
  await loadLocale();
  wireNav();
  const version = t("about.version", { version: await invoke<string>("app_version") });
  $("version").textContent = version;
  $("about-version").textContent = `${version}.`;
  $("preview-leaf").append(
    ...SAMPLE.unicode.map((line) => {
      const row = document.createElement("span");
      row.className = "line";
      row.textContent = line;
      return row;
    }),
  );
  sounds = await invoke<Sound[]>("list_sounds");
  current = await invoke<Settings>("get_settings");
  shortcut = new ShortcutField(
    { keys: $("shortcut"), change: $("change-shortcut"), note: $("shortcut-hint"), command: $("shortcut-command") },
    () => current.shortcut,
    async (accel) => {
      const next = { ...current, shortcut: accel };
      await invoke("save_settings", { settings: next });
      current = next;
    },
  );
  await shortcut.start();
  show(current);
  wireControls();
  await showAbout();
  showUpdateStatus(await invoke<UpdateStatus>("update_status"));
  // A download may already run: the next event brings its numbers.
  await showModel();
  await listen<Progress>("download-progress", showProgress);
  await listen<UpdateStatus>("update-status", showUpdateStatus);
  // The tray menu, the guide and the update window change settings behind this window's back.
  await listen<Settings>("settings-changed", (s) => {
    current = s;
    show(s);
  });
  wireModel();
  $("show-guide").addEventListener("click", () => void invoke("open_guide"));
  $("check-now").addEventListener("click", () => void invoke("check_for_updates"));
  await document.fonts.load('20px "Jomolhari"', "བོད");
  // A window of the wrong height is better than none.
  await restoreHeight().catch((e) => console.error("cannot restore the window's height", e));
  await revealWindow();
}

void main();

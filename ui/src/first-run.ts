import {
  clearTitleBar,
  closeWindow,
  formatBytes,
  invoke,
  isLinux,
  isMac,
  listen,
  loadLocale,
  prettyShortcut,
  resizeWindow,
  revealWindow,
  t,
} from "./i18n";

interface Progress {
  downloaded: number;
  total: number;
  state: "running" | "paused" | "verifying" | "done" | "error";
  message: string | null;
}
interface ModelStatus {
  version: string | null;
  bytes: number;
}
interface Settings {
  shortcut: string;
}

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

let modelReady = false;
let screenReady = false;
let shortcut = "";
/// How the capture shortcut is set (see the settings window): under "system" the user binds `command`.
let support: "app" | "portal" | "system" = "app";
let command = "";
/// The keys a Wayland desktop reports for the shortcut; null until it has bound them.
let portalTrigger: string | null = null;

function refreshReady(): void {
  const ready = $("ready");
  const done = modelReady && screenReady;
  // Where no key can be pressed yet, the way to capture is shown at once, not after the other steps.
  ready.hidden = !done && support !== "system";
  if (support === "system") {
    const hint = t("settings.shortcut_system_hint");
    ready.textContent = done ? t("first_run.ready_system", { hint }) : hint;
    const code = document.createElement("code");
    code.className = "command";
    code.textContent = command;
    ready.append(code);
  } else if (support === "portal" && portalTrigger === null) {
    ready.textContent = t("first_run.ready_portal_pending");
  } else {
    ready.textContent = t("first_run.ready", { shortcut: portalTrigger ?? prettyShortcut(shortcut) });
  }
}

/// Read how this desktop lets the app have a shortcut; again when it changes (a refused bind turns
/// "portal" into "system").
async function refreshShortcut(): Promise<void> {
  support = await invoke<typeof support>("shortcut_support");
  portalTrigger = support === "portal" ? await invoke<string | null>("portal_shortcut") : null;
  if (support === "system") command = await invoke<string>("capture_command");
  refreshReady();
}

function showProgress(p: Progress): void {
  const bar = $<HTMLProgressElement>("bar");
  const status = $("model-status");
  const download = $<HTMLButtonElement>("download");
  const pause = $("pause");
  status.className = "muted";
  bar.hidden = p.state === "done";
  status.hidden = false;
  if (p.total > 0) {
    bar.max = p.total;
    bar.value = p.downloaded;
  }
  const amounts = { done: formatBytes(p.downloaded), total: formatBytes(p.total) };
  pause.hidden = !(p.state === "running");
  download.hidden = p.state === "running" || p.state === "verifying" || p.state === "done";
  download.disabled = false;
  switch (p.state) {
    case "running":
      status.textContent = t("first_run.progress", amounts);
      break;
    case "verifying":
      status.textContent = t("first_run.verifying");
      break;
    case "paused":
      status.textContent = t("first_run.paused", amounts);
      download.textContent = t("first_run.resume");
      break;
    case "done":
      status.textContent = t("first_run.model_ready");
      status.className = "ok";
      modelReady = true;
      refreshReady();
      break;
    case "error":
      status.textContent = t("first_run.error", { message: p.message ?? "" });
      status.className = "error";
      download.textContent = t("first_run.retry");
      break;
  }
}

async function pollScreenRecording(): Promise<void> {
  const granted = await invoke<boolean>("screen_recording_status");
  const status = $("screen-status");
  status.textContent = t(granted ? "first_run.screen_granted" : "first_run.screen_missing");
  status.className = granted ? "ok" : "muted";
  screenReady = granted;
  refreshReady();
}

async function main(): Promise<void> {
  await loadLocale();
  shortcut = (await invoke<Settings>("get_settings")).shortcut;
  // Listening first, so a change between the two reads is not lost.
  if (isLinux) await listen("portal-trigger", () => void refreshShortcut());
  await refreshShortcut();
  await listen<Progress>("download-progress", showProgress);

  const model = await invoke<ModelStatus>("model_status");
  if (model.bytes > 0) {
    modelReady = true;
    $("download").hidden = true;
    $("model-status").hidden = false;
    $("model-status").textContent = t("first_run.model_ready");
    $("model-status").className = "ok";
  }

  $("download").addEventListener("click", () => {
    $<HTMLButtonElement>("download").disabled = true;
    invoke("start_download").catch((e) =>
      showProgress({ downloaded: 0, total: 0, state: "error", message: String(e) }),
    );
  });
  $("pause").addEventListener("click", () => void invoke("pause_download"));
  $("open-screen").addEventListener("click", () => void invoke("open_screen_recording_settings"));
  $("close").addEventListener("click", () => void closeWindow());

  if (isMac) {
    await pollScreenRecording();
    await clearTitleBar();
    await revealWindow();
    setInterval(() => void pollScreenRecording(), 1500);
  } else {
    await dropScreenStep();
    await revealWindow();
  }
}

/// Only macOS asks permission to read the screen: elsewhere the step goes, and the window loses its height.
async function dropScreenStep(): Promise<void> {
  const bottom = (): number => $("close").getBoundingClientRect().bottom;
  const before = bottom();
  $("screen-step").hidden = true;
  screenReady = true;
  refreshReady();
  await resizeWindow(window.innerWidth, window.innerHeight - (before - bottom()));
}

void main();

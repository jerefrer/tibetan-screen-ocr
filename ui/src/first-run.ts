import { PRAYER, SUCCESS_ICON, lockup, syllables } from "./brand";
import { type Step, firstStep, mustResumeDownload, steps } from "./guide";
import { closeWindow, formatBytes, invoke, isMac, listen, loadLocale, os, prettyShortcut, revealWindow, t } from "./i18n";
import { ShortcutField } from "./shortcut";

interface Progress {
  downloaded: number;
  total: number;
  state: "running" | "paused" | "verifying" | "done" | "error";
  message: string | null;
}
interface ModelStatus {
  bytes: number;
  downloading: boolean;
  partial: boolean;
}
interface Settings {
  shortcut: string;
  start_at_login: boolean;
  check_updates: boolean;
  auto_install: boolean;
  guide_step: Step | null;
  screen_recording_asked: boolean;
  feedback: "notification" | "sound" | "both";
}
/// What a capture made while this window is open gave (`GuideCapture` in guide.rs).
type Capture =
  | { state: "no_model" | "no_permission" | "reading" | "cancelled" | "no_text" }
  | { state: "copied"; text: string }
  | { state: "failed"; message: string };

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

let settings: Settings;
/// The guide is shown again after it was over: its steps are not kept for the next launch.
let replay = false;
let step: Step = "welcome";
let permitted = !isMac;
/// The user was sent to macOS's question or to System Settings.
let askedPermission = false;
/// They came back from it and the app still sees no permission.
let backWithoutPermission = false;
let model: "none" | "partial" | "starting" | Progress["state"] = "none";
let progress: Progress = { downloaded: 0, total: 0, state: "running", message: null };
let capture: Capture | null = null;
let shortcut: ShortcutField;
/// macOS may still ask to let the app read the screen directly.
let expectsQuestion = false;
let settledAccess = false;
/// macOS's answer about notifications (`NotificationAccess` in notification_access.rs).
let access: "unasked" | "allowed" | "denied" = "unasked";
/// macOS's message about them is on screen.
let askedNotifications = false;

const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;

function element(tag: string, className = "", text = ""): HTMLElement {
  const el = document.createElement(tag);
  if (className) el.className = className;
  el.textContent = text;
  return el;
}

function button(key: string, run: () => void, className = ""): HTMLButtonElement {
  const b = element("button", className, t(key)) as HTMLButtonElement;
  b.type = "button";
  b.addEventListener("click", run);
  return b;
}

/// The large tick that says a step is settled.
function success(key: string): HTMLElement {
  const box = element("div", "success");
  box.innerHTML = SUCCESS_ICON;
  box.append(element("strong", "", t(key)));
  return box;
}

// The picture on top of each step.

function leaf(): HTMLElement {
  const box = element("div", "leaf");
  const p = element("p", "tib");
  p.lang = "bo";
  for (const line of PRAYER) {
    const row = element("span", "line");
    row.append(...syllables(line).map((s) => element("span", "syllable", s)));
    p.append(row);
  }
  box.append(p);
  return box;
}

/// The gesture the app is about: gold corners drawn over the last line, then "Copied".
function demo(box: HTMLElement): void {
  const line = box.querySelectorAll<HTMLElement>(".line")[PRAYER.length - 1];
  const words = line.children;
  const paper = box.getBoundingClientRect();
  const from = words[0].getBoundingClientRect();
  const to = words[words.length - 1].getBoundingClientRect();
  const width = to.right - from.left + 14;
  const corners = element("i", "corners");
  Object.assign(corners.style, {
    left: `${from.left - paper.left - 7}px`,
    top: `${from.top - paper.top + 1}px`,
    height: `${from.height - 2}px`,
    width: `${width}px`,
  });
  const copied = element("span", "bubble", t("first_run.copied"));
  Object.assign(copied.style, { right: "20px", bottom: "-19px" });
  box.append(corners, copied);
  if (calm) return;
  corners.animate([{ width: "36px" }, { width: `${width}px` }], { duration: 1100, delay: 500, easing: "cubic-bezier(.4,0,.2,1)", fill: "backwards" });
  copied.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 180, delay: 1750, fill: "backwards" });
}

/// The list in System Settings the user is about to see.
function permissionPicture(): HTMLElement {
  const box = element("div", "system-pane");
  box.setAttribute("aria-hidden", "true");
  const row = element("div", "system-row");
  const icon = document.createElement("img");
  icon.src = "app-icon.png";
  icon.alt = "";
  row.append(icon, element("span", "", t("notify.title")), element("i", `system-switch${permitted ? " on" : ""}`));
  box.append(element("b", "", t("first_run.screen_pane")), element("small", "", t("first_run.screen_pane_text")), row);
  return box;
}

/// A notification at the top right of the screen: macOS's question with its choices open, then what a capture
/// shows once it is answered, faded when the answer is no.
function notificationPicture(): HTMLElement {
  const box = element("div", "desktop desktop-mac");
  box.setAttribute("aria-hidden", "true");
  const bar = element("div", "desktop-bar");
  bar.append(element("span", "", new Date().toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })));
  const asks = access === "unasked";
  const banner = element("div", `banner${access === "denied" ? " off" : ""}`);
  const icon = document.createElement("img");
  icon.src = "app-icon.png";
  icon.alt = "";
  const text = element("div");
  text.append(
    element("b", "", t(asks ? "first_run.notify_question" : "notify.title")),
    element("span", "", asks ? t("first_run.notify_question_text") : t("notify.copied", { preview: PRAYER[0] })),
  );
  banner.append(icon, text);
  box.append(bar, banner);
  if (asks) {
    banner.append(element("i", "banner-options", t("first_run.notify_options")));
    const choices = element("div", "desktop-menu banner-menu");
    choices.append(element("div", "current", t("first_run.notify_choice_allow")), element("div", "", t("first_run.notify_choice_deny")));
    box.append(choices);
  }
  return box;
}

/// Where the app stays: the menu bar, the Windows taskbar or the desktop's top bar, with its menu open.
function trayPicture(): HTMLElement {
  const box = element("div", `desktop desktop-${os}`);
  box.setAttribute("aria-hidden", "true");
  const bar = element("div", "desktop-bar");
  const icon = document.createElement("img");
  icon.src = "tray-icon.png";
  icon.alt = "";
  const time = new Date().toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  bar.append(icon, element("span", "", time));
  const menu = element("div", "desktop-menu");
  const first = element("div", "current");
  first.append(element("span", "", t("tray.capture")), element("span", "", keysText()));
  menu.append(first, element("hr"), element("div", "", t("tray.settings")), element("div", "", t("tray.check_updates")), element("hr"), element("div", "", t("tray.quit")));
  box.append(bar, menu);
  return box;
}

const keysText = (): string =>
  shortcut.support === "app" ? prettyShortcut(settings.shortcut) : shortcut.keys().join("+");

function renderScene(): void {
  const scene = $("scene");
  if (step === "permission") return scene.replaceChildren(permissionPicture());
  if (step === "notify") return scene.replaceChildren(notificationPicture());
  if (step === "ready") return scene.replaceChildren(trayPicture());
  const paper = leaf();
  scene.replaceChildren(paper);
  if (step === "welcome") demo(paper);
  if (step === "model") inkSyllables();
  // Dragging works only once the keys are pressed: point at them when someone drags straight away.
  if (step === "try") paper.addEventListener("pointerdown", () => {
    $("keys").animate([{ transform: "none" }, { transform: "scale(1.12)" }, { transform: "none" }], { duration: 320, easing: "ease-out" });
  });
}

/// The text comes in with the download.
function inkSyllables(): void {
  if (step !== "model") return;
  const all = document.querySelectorAll<HTMLElement>("#scene .syllable");
  const share = modelReady() || model === "verifying" ? 1 : progress.total > 0 ? progress.downloaded / progress.total : 0;
  all.forEach((s, i) => s.classList.toggle("faint", i >= share * all.length));
}

// Each step's own controls.

const modelReady = (): boolean => model === "done";
const downloading = (): boolean => model === "starting" || model === "running" || model === "verifying";

function startDownload(): void {
  model = "starting";
  renderModel();
  invoke("start_download").catch((e) => onProgress({ downloaded: 0, total: 0, state: "error", message: String(e) }));
}

function renderModel(): void {
  const box = $("model-state");
  const amounts = { done: formatBytes(progress.downloaded), total: formatBytes(progress.total) };
  if (model === "done") {
    box.replaceChildren(success("first_run.model_ready"));
  } else if (model === "none" || model === "partial") {
    box.replaceChildren(button(model === "none" ? "first_run.download" : "first_run.resume", startDownload, "primary"));
  } else {
    const bar = document.createElement("progress");
    if (progress.total > 0) {
      bar.max = progress.total;
      bar.value = progress.downloaded;
    }
    const row = element("div", "download-row");
    const text = {
      starting: t("first_run.starting"),
      running: t("first_run.progress", amounts),
      verifying: t("first_run.verifying"),
      paused: t("first_run.paused", amounts),
      error: t("first_run.error", { message: progress.message ?? "" }),
    }[model];
    row.append(element("span", model === "error" ? "error" : "", text));
    if (model === "running") row.append(button("first_run.pause", () => void invoke("pause_download")));
    if (model === "paused") row.append(button("first_run.resume", startDownload));
    if (model === "error") row.append(button("first_run.retry", startDownload));
    const download = element("div", "download");
    // A failure before the first byte has no size to show.
    if (model !== "error" || progress.total > 0) download.append(bar);
    download.append(row);
    box.replaceChildren(download);
  }
  inkSyllables();
  if (step === "model") renderFoot();
  if (step === "try") renderResult();
}

function onProgress(p: Progress): void {
  // A failed attempt reports no bytes: keep the ones the bar already shows.
  progress = p.state === "error" && p.total === 0 ? { ...progress, state: p.state, message: p.message } : p;
  model = p.state;
  renderModel();
}

function renderPermission(): void {
  const box = $("screen-state");
  if (permitted) {
    box.replaceChildren(success("first_run.screen_granted"));
  } else if (!askedPermission) {
    box.replaceChildren(button(settings.screen_recording_asked ? "first_run.screen_open" : "first_run.screen_allow", askPermission, "primary"));
  } else {
    const waiting = element("div", "waiting");
    waiting.append(element("i", "spinner"), element("span", "", t("first_run.screen_waiting")), button("first_run.screen_open", askPermission));
    box.replaceChildren(waiting);
    if (backWithoutPermission) {
      const restart = element("div", "waiting");
      restart.append(element("span", "", t("first_run.screen_restart_hint")), button("first_run.screen_restart", () => void invoke("restart_app")));
      box.append(restart);
    } else {
      box.append(element("p", "help", t("first_run.screen_reopen_hint")));
    }
  }
  if (step === "permission") renderFoot();
}

function askPermission(): void {
  askedPermission = true;
  backWithoutPermission = false;
  void invoke("open_screen_recording_settings");
  renderPermission();
}

/// Ask while the answer matters. One question at a time: the app may start a process to know.
async function watchPermission(): Promise<void> {
  if (!permitted && (step === "permission" || step === "try")) {
    permitted = await invoke<boolean>("screen_recording_status");
    if (permitted) {
      if (step === "permission") renderScene();
      renderPermission();
      if (step === "try") {
        renderResult();
        settleDirectAccess();
        stayInFront();
      }
    }
  }
  if (!permitted) setTimeout(() => void watchPermission(), 1500);
}

function renderNotifications(): void {
  const box = $("notify-state");
  if (access === "allowed") {
    box.replaceChildren(success("first_run.notify_allowed"));
  } else if (access === "denied") {
    const denied = element("div", "waiting");
    denied.append(element("span", "", t("first_run.notify_denied")), button("first_run.notify_open", allowNotifications), button("first_run.notify_sound", justSound));
    box.replaceChildren(denied);
  } else if (askedNotifications) {
    const waiting = element("div", "waiting");
    waiting.append(element("i", "spinner"), element("span", "", t("first_run.notify_waiting")));
    box.replaceChildren(waiting);
  } else {
    const choice = element("div", "waiting");
    choice.append(button("first_run.notify_allow", allowNotifications, "primary"), button("first_run.notify_sound", justSound));
    box.replaceChildren(choice);
  }
  if (step === "notify") renderFoot();
}

function allowNotifications(): void {
  askedNotifications = true;
  void invoke("allow_notifications");
  // Someone who had chosen the sound alone wants both now.
  if (settings.feedback === "sound") void change({ feedback: "both" });
  renderNotifications();
}

/// No notification, so nothing for macOS to ask later.
function justSound(): void {
  void change({ feedback: "sound" }).then(() => go("ready"));
}

/// Follow macOS's answer while the step is open, also when it is given in System Settings.
async function watchNotifications(): Promise<void> {
  if (step !== "notify") return;
  const now = await invoke<typeof access>("notification_access");
  if (now !== access) {
    access = now;
    if (step === "notify") renderScene();
    renderNotifications();
  }
  setTimeout(() => void watchNotifications(), 1000);
}

function renderShortcut(): void {
  // Without keys to press yet, a button makes the capture.
  const none = shortcut.keys().length === 0;
  $("press").hidden = none || shortcut.recording;
  $("press-then").hidden = none || shortcut.recording;
  $("capture").hidden = !none;
  if (step === "ready") renderScene();
  $("ready-text").textContent = none ? t("first_run.ready_no_keys") : t("first_run.ready", { shortcut: keysText() });
}

/// The largest letters that let the whole text show; the longest texts scroll at the smallest size.
function fitText(text: HTMLElement, box: HTMLElement): void {
  const style = getComputedStyle(box);
  const room = box.clientHeight - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom);
  for (let size = 40; size >= 16; size -= 1) {
    text.style.fontSize = `${size}px`;
    if (text.scrollHeight <= room) return;
  }
}

function renderResult(): void {
  const box = $("result");
  const say = (text: string, action?: HTMLElement): void => {
    box.className = "result";
    box.replaceChildren(element("span", "", text), ...(action ? [action] : []));
  };
  if (capture?.state === "copied") {
    box.className = "result full";
    const text = element("div", "tib captured", capture.text);
    box.replaceChildren(success("first_run.try_copied"), text);
    fitText(text, box);
  } else if (!permitted) {
    say(t("first_run.try_no_permission"), button("first_run.try_allow", () => go("permission")));
  } else if (model === "verifying") {
    say(t("first_run.try_verifying"));
  } else if (downloading()) {
    const percent = progress.total > 0 ? Math.floor((progress.downloaded / progress.total) * 100) : 0;
    say(t("first_run.try_downloading", { percent }));
  } else if (!modelReady()) {
    say(t("first_run.try_no_model"), button("first_run.try_get_model", () => go("model")));
  } else if (capture?.state === "reading") {
    say("");
    const reading = element("div", "waiting");
    reading.append(element("i", "spinner"), element("strong", "", t("first_run.try_reading")));
    box.replaceChildren(reading, element("span", "", t("first_run.try_reading_hint")));
  } else if (capture?.state === "no_text") {
    say(t("first_run.try_no_text"));
  } else if (capture?.state === "failed") {
    say(t("first_run.try_failed", { message: capture.message }));
  } else {
    say(t("first_run.try_empty"));
    if (expectsQuestion) box.append(element("span", "help", t("first_run.try_direct_access")));
  }
  if (step === "try") renderFoot();
}

function onCapture(c: Capture): void {
  // A cancel leaves the last result in place, but not the "reading" sign.
  if (c.state === "cancelled" && capture?.state !== "reading") return;
  capture = c.state === "cancelled" ? null : c;
  if (c.state === "copied") expectsQuestion = false;
  if (c.state === "no_permission") permitted = false;
  if (step === "try") {
    renderResult();
    stayInFront();
  }
}

/// Get macOS's last question about the screen out of the way here, where the guide explains it, instead of
/// over a capture.
function settleDirectAccess(): void {
  if (!isMac || replay || !permitted) return;
  if (step === "try" && !settledAccess) {
    settledAccess = true;
    void invoke<boolean>("settle_direct_access").then((asks) => {
      expectsQuestion = asks && capture === null;
      renderResult();
    });
  }
}

/// The text to capture stays over the other windows until it has been.
function stayInFront(): void {
  void invoke("keep_guide_in_front", { on: isMac && step === "try" && permitted && capture?.state !== "copied" });
}

// Moving between the steps.

/// One main button at a time: "Continue" leads only once the step's own button has done its work.
function renderFoot(): void {
  const next = $<HTMLButtonElement>("next");
  const settled = {
    welcome: true,
    model: modelReady() || downloading() || model === "paused",
    permission: permitted,
    try: capture?.state === "copied",
    notify: access === "allowed",
    ready: true,
  }[step];
  const label = { welcome: "first_run.start", ready: "first_run.done" } as Record<Step, string>;
  next.textContent = t(settled ? (label[step] ?? "first_run.continue") : step === "try" ? "first_run.skip" : "first_run.later");
  next.className = settled ? "primary" : "quiet";
  $("back").hidden = step === "welcome";
  $("open-settings").hidden = step !== "ready";
}

function renderDots(): void {
  $("dots").replaceChildren(
    ...steps(isMac).map((s) => {
      const dot = element("button") as HTMLButtonElement;
      dot.type = "button";
      dot.setAttribute("aria-label", t(`first_run.step_${s}`));
      if (s === step) dot.setAttribute("aria-current", "step");
      dot.addEventListener("click", () => go(s));
      return dot;
    }),
  );
}

function go(to: Step): void {
  step = to;
  if (!replay) void invoke("set_guide_step", { step: to === "ready" ? null : to });
  for (const s of steps(isMac)) $(`step-${s}`).hidden = s !== to;
  document.body.dataset.step = to;
  renderScene();
  renderDots();
  renderModel();
  renderPermission();
  renderShortcut();
  renderResult();
  renderNotifications();
  renderFoot();
  settleDirectAccess();
  stayInFront();
  if (to === "notify") void watchNotifications();
}

function move(by: number): void {
  const all = steps(isMac);
  const to = all[all.indexOf(step) + by];
  if (to) go(to);
  else void closeWindow();
}

function showSwitches(): void {
  $<HTMLInputElement>("start-at-login").checked = settings.start_at_login;
  $<HTMLInputElement>("auto-install").checked = settings.check_updates && settings.auto_install;
}

/// Save one setting over the app's current ones.
async function change(part: Partial<Settings>): Promise<void> {
  const next = { ...(await invoke<Settings>("get_settings")), ...part };
  await invoke("save_settings", { settings: next });
  settings = next;
}

function wire(): void {
  $("back").addEventListener("click", () => move(-1));
  $("next").addEventListener("click", () => move(1));
  $("open-settings").addEventListener("click", () => {
    void invoke("open_settings").then(closeWindow);
  });
  $("capture").addEventListener("click", () => void invoke("capture_now"));
  $<HTMLInputElement>("start-at-login").addEventListener("change", (e) => {
    const box = e.target as HTMLInputElement;
    $("ready-message").textContent = "";
    change({ start_at_login: box.checked }).catch((err) => {
      box.checked = settings.start_at_login;
      $("ready-message").textContent = t("settings.save_failed", { message: String(err) });
    });
  });
  // On from the start: the guide says so and lets the user refuse. The app turns the checks on with it.
  $("auto-install").addEventListener("change", (e) => {
    void invoke("set_auto_install", { on: (e.target as HTMLInputElement).checked });
  });
  // Back from System Settings with nothing seen: offer the restart, after the time of one more question.
  window.addEventListener("focus", () => {
    if (step !== "permission" || !askedPermission || permitted) return;
    setTimeout(() => {
      if (permitted || !document.hasFocus()) return;
      backWithoutPermission = true;
      renderPermission();
    }, 2500);
  });
}

async function main(): Promise<void> {
  await loadLocale();
  $("lockup").replaceWith(lockup());
  settings = await invoke<Settings>("get_settings");
  replay = settings.guide_step === null;
  shortcut = new ShortcutField(
    { keys: $("keys"), change: $("change-shortcut"), note: $("shortcut-note"), command: $("shortcut-command") },
    () => settings.shortcut,
    (accel) => change({ shortcut: accel }),
    renderShortcut,
  );
  await listen<Progress>("download-progress", onProgress);
  await listen("model-deleted", () => {
    model = "none";
    renderModel();
  });
  await listen<Capture>("guide-capture", onCapture);
  await listen<Settings>("settings-changed", (s) => {
    settings = s;
    showSwitches();
    shortcut.show();
    renderShortcut();
  });
  const status = await invoke<ModelStatus>("model_status");
  model = status.bytes > 0 ? "done" : status.downloading ? "running" : status.partial ? "partial" : "none";
  if (isMac) permitted = await invoke<boolean>("screen_recording_status");
  showSwitches();
  const situation = {
    saved: settings.guide_step,
    asksPermission: isMac,
    permitted,
    modelReady: status.bytes > 0,
    downloading: status.downloading,
    partial: status.partial,
  };
  await shortcut.start();
  await document.fonts.load('20px "Jomolhari"', "བོད");
  wire();
  go(firstStep(situation));
  if (mustResumeDownload(situation)) startDownload();
  if (!permitted) void watchPermission();
  await revealWindow();
}

void main();

import { closeWindow, fitWindowToPage, invoke, listen, loadLocale, resizeWindow, revealWindow, t } from "./i18n";

type Span = { kind: "text" | "strong" | "code"; text: string };
type Block =
  | { kind: "heading" | "paragraph" | "quote"; spans: Span[] }
  | { kind: "list"; items: Span[][] };
type Status =
  | { state: "idle" | "checking" }
  | { state: "downloading"; version: string; percent: number | null }
  | { state: "ready"; version: string; current: string; notes: Block[] }
  | { state: "up-to-date"; current: string }
  | { state: "failed"; message: string };
interface Settings {
  check_updates: boolean;
  auto_install: boolean;
}

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

/// A button's label and action; `null` hides it.
type Action = { label: string; run: () => void } | null;

const close = (): void => void closeWindow();

/// The window's width and its height with release notes (`windows.rs`); without notes it shrinks to fit.
const WIDTH = 520;
const FULL_HEIGHT = 440;

function fitWindow(withNotes: boolean): void {
  document.body.classList.toggle("compact", !withNotes);
  if (withNotes) {
    void resizeWindow(WIDTH, FULL_HEIGHT);
  } else {
    void fitWindowToPage(WIDTH, Math.ceil(document.body.getBoundingClientRect().height));
  }
}

function setButton(id: string, action: Action): void {
  const b = $<HTMLButtonElement>(id);
  b.hidden = action === null;
  if (action) {
    b.textContent = action.label;
    b.onclick = action.run;
  }
}

/// The notes come from the release feed: built with `textContent` only, never parsed as HTML.
function spansInto(parent: HTMLElement, spans: Span[]): void {
  for (const s of spans) {
    if (s.kind === "text") {
      parent.append(s.text);
    } else {
      const el = document.createElement(s.kind === "strong" ? "strong" : "code");
      el.textContent = s.text;
      parent.append(el);
    }
  }
}

function renderNotes(blocks: Block[]): void {
  const box = $("notes");
  box.replaceChildren();
  if (blocks.length === 0) {
    const p = document.createElement("p");
    p.className = "muted";
    p.textContent = t("update.no_notes");
    box.append(p);
    return;
  }
  for (const b of blocks) {
    if (b.kind === "list") {
      const ul = document.createElement("ul");
      for (const item of b.items) {
        const li = document.createElement("li");
        spansInto(li, item);
        ul.append(li);
      }
      box.append(ul);
    } else {
      const el = document.createElement(b.kind === "heading" ? "h3" : "p");
      if (b.kind === "quote") el.className = "quote";
      spansInto(el, b.spans);
      box.append(el);
    }
  }
}

function show(s: Status): void {
  const title = $("title");
  const subtitle = $("subtitle");
  const progressBox = $("progress-box");
  const progress = $<HTMLProgressElement>("progress");
  const progressText = $("progress-text");
  progressBox.hidden = s.state !== "checking" && s.state !== "downloading";
  $("notes-box").hidden = s.state !== "ready";
  subtitle.textContent = "";
  progressText.textContent = "";
  const ok: Action = { label: t("update.ok"), run: close };
  switch (s.state) {
    case "idle":
    case "checking":
      title.textContent = t("update.checking");
      // No value: an indeterminate bar.
      progress.removeAttribute("value");
      setButton("secondary", null);
      setButton("primary", { label: t("common.close"), run: close });
      break;
    case "downloading":
      title.textContent = t("update.downloading", { version: s.version });
      if (s.percent === null) {
        progress.removeAttribute("value");
      } else {
        progress.max = 100;
        progress.value = s.percent;
        progressText.textContent = t("update.downloading_percent", { percent: s.percent });
      }
      subtitle.textContent = t("update.downloading_hint");
      setButton("secondary", null);
      setButton("primary", { label: t("common.close"), run: close });
      break;
    case "ready":
      title.textContent = t("update.ready", { version: s.version });
      subtitle.textContent = t("update.ready_sub", { current: s.current });
      renderNotes(s.notes);
      setButton("secondary", { label: t("update.later"), run: close });
      setButton("primary", {
        label: t("update.restart"),
        run: () => {
          $<HTMLButtonElement>("primary").disabled = true;
          void invoke("install_update").finally(() => ($<HTMLButtonElement>("primary").disabled = false));
        },
      });
      break;
    case "up-to-date":
      title.textContent = t("update.up_to_date");
      subtitle.textContent = t("update.up_to_date_sub", { current: s.current });
      setButton("secondary", null);
      setButton("primary", ok);
      break;
    case "failed":
      title.textContent = t("update.failed");
      subtitle.textContent = s.message;
      setButton("secondary", { label: t("common.close"), run: close });
      setButton("primary", { label: t("update.retry"), run: () => void invoke("check_for_updates") });
      break;
  }
  fitWindow(s.state === "ready");
}

function showSettings(s: Settings): void {
  $<HTMLInputElement>("auto-install").checked = s.check_updates && s.auto_install;
}

async function main(): Promise<void> {
  await loadLocale();
  showSettings(await invoke<Settings>("get_settings"));
  show(await invoke<Status>("update_status"));
  await revealWindow();
  await listen<Status>("update-status", show);
  await listen<Settings>("settings-changed", showSettings);
  $<HTMLInputElement>("auto-install").addEventListener("change", (e) => {
    void invoke("set_auto_install", { on: (e.target as HTMLInputElement).checked });
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") close();
  });
}

void main();

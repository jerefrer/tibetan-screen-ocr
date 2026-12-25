// Shared by every window: the Tauri bridge and the UI strings from the `locale` command.

export interface TauriGlobal {
  core: {
    invoke<T = unknown>(
      cmd: string,
      args?: Record<string, unknown> | Uint8Array,
      options?: { headers: Record<string, string> },
    ): Promise<T>;
  };
  event: {
    listen<T>(name: string, handler: (event: { payload: T }) => void): Promise<() => void>;
  };
  window: {
    getCurrentWindow(): {
      close(): Promise<void>;
      show(): Promise<void>;
      setFocus(): Promise<void>;
      setSize(size: unknown): Promise<void>;
      center(): Promise<void>;
      innerSize(): Promise<{ height: number }>;
      scaleFactor(): Promise<number>;
    };
  };
  dpi: { LogicalSize: new (width: number, height: number) => unknown };
}

declare global {
  interface Window {
    __TAURI__: TauriGlobal;
  }
}

export const invoke = <T = unknown>(cmd: string, args?: Record<string, unknown>): Promise<T> =>
  window.__TAURI__.core.invoke<T>(cmd, args);

/// Send `bytes` as the raw request body, with `headers`; the command reads them from its `Request`.
export const invokeRaw = <T = unknown>(cmd: string, bytes: Uint8Array, headers: Record<string, string>): Promise<T> =>
  window.__TAURI__.core.invoke<T>(cmd, bytes, { headers });

export const listen = <T>(name: string, handler: (payload: T) => void): Promise<() => void> =>
  window.__TAURI__.event.listen<T>(name, (e) => handler(e.payload));

/// Show this window, built hidden so the empty page is never seen. Call once the content is drawn.
export async function revealWindow(): Promise<void> {
  const w = window.__TAURI__.window.getCurrentWindow();
  await w.show();
  await w.setFocus();
}

export const closeWindow = (): Promise<void> => window.__TAURI__.window.getCurrentWindow().close();

/// Resize this window's content area, in points.
export const resizeWindow = (width: number, height: number): Promise<void> =>
  window.__TAURI__.window.getCurrentWindow().setSize(new window.__TAURI__.dpi.LogicalSize(width, height));

/// The window's content area, and how much of its top the title bar covers: macOS 26 lays the title bar
/// over the content area (32 points), so the page gets less than the size `windows.rs` gave the window.
async function contentAndCovered(): Promise<{ content: number; covered: number }> {
  const w = window.__TAURI__.window.getCurrentWindow();
  const content = (await w.innerSize()).height / (await w.scaleFactor());
  return { content, covered: Math.max(0, Math.round(content - window.innerHeight)) };
}

/// Resize this window so the page gets `height` points, whatever the title bar covers.
export async function fitWindowToPage(width: number, height: number): Promise<void> {
  const { covered } = await contentAndCovered();
  await resizeWindow(width, height + covered);
}

/// Put this window back in the middle of its screen.
export const centerWindow = (): Promise<void> => window.__TAURI__.window.getCurrentWindow().center();

let strings: Record<string, string> = {};

/// Fetch the strings once, then translate every `data-i18n` element. Call before anything else.
export async function loadLocale(): Promise<void> {
  strings = await invoke<Record<string, string>>("locale");
  document.querySelectorAll<HTMLElement>("[data-i18n]").forEach((el) => {
    el.textContent = t(el.dataset.i18n!);
  });
  document.title = t(document.documentElement.dataset.titleKey ?? "");
}

/// The string for `key` with each `{name}` replaced; the key itself when it has no string.
export function t(key: string, vars: Record<string, string | number> = {}): string {
  let text = strings[key] ?? key;
  for (const [name, value] of Object.entries(vars)) text = text.split(`{${name}}`).join(String(value));
  return text;
}

export function formatBytes(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(2)} GB`;
  return `${Math.round(n / 1e6)} MB`;
}

const userAgent = globalThis.navigator?.userAgent ?? "";
/// The OS this window runs on; `style.css` reads it from the `os-…` class on the root.
export const os: "mac" | "windows" | "linux" = userAgent.includes("Windows")
  ? "windows"
  : userAgent.includes("Mac")
    ? "mac"
    : "linux";
globalThis.document?.documentElement.classList.add(`os-${os}`);

/// Whether this window runs on Linux, where the desktop may own the capture shortcut.
export const isLinux = os === "linux";

/// Whether this window runs on macOS, whose shortcuts are shown with symbols.
export const isMac = os === "mac";

/// The keys of an accelerator ("CommandOrControl+Alt+T") as this OS writes them, modifiers in its usual
/// order: ⌥ ⌘ T on macOS; Ctrl, Alt, T elsewhere, where Command is the Windows key.
export function shortcutKeys(accel: string, mac = isMac): string[] {
  const names: Record<string, string> = mac
    ? { CommandOrControl: "⌘", Command: "⌘", Cmd: "⌘", Super: "⌘", Control: "⌃", Ctrl: "⌃", Alt: "⌥", Option: "⌥", Shift: "⇧" }
    : { CommandOrControl: "Ctrl", Control: "Ctrl", Command: "Win", Cmd: "Win", Super: "Win", Option: "Alt" };
  const order = mac ? ["⌃", "⌥", "⇧", "⌘"] : ["Ctrl", "Win", "Alt", "Shift"];
  const rank = (key: string): number => (order.includes(key) ? order.indexOf(key) : order.length);
  return accel
    .split("+")
    .map((p) => names[p] ?? p)
    .sort((a, b) => rank(a) - rank(b));
}

/// The accelerator on one line: "⌥⌘T" on macOS, "Ctrl+Alt+T" elsewhere.
export const prettyShortcut = (accel: string): string => shortcutKeys(accel).join(isMac ? "" : "+");

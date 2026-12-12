import { clearTitleBar, invoke, loadLocale, revealWindow, t } from "./i18n";

const $ = (id: string): HTMLElement => document.getElementById(id)!;

async function main(): Promise<void> {
  await loadLocale();
  // The webview has no opener: a plain click would navigate this window away.
  $("repo").addEventListener("click", (e) => {
    e.preventDefault();
    void invoke("open_repository");
  });
  const version = await invoke<string>("app_version");
  $("version").textContent = t("about.version", { version });
  const licences = await invoke<{ llama: string; model: string }>("licences");
  $("licence-llama").textContent = licences.llama;
  $("licence-model").textContent = licences.model;
  await clearTitleBar();
  await revealWindow();
}

void main();

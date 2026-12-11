import { invoke, loadLocale, t } from "./i18n";

const $ = (id: string): HTMLElement => document.getElementById(id)!;

async function main(): Promise<void> {
  await loadLocale();
  const version = await invoke<string>("app_version");
  $("version").textContent = t("about.version", { version });
  const licences = await invoke<{ llama: string; model: string }>("licences");
  $("licence-llama").textContent = licences.llama;
  $("licence-model").textContent = licences.model;
}

void main();

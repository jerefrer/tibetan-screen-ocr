// What the guide and the settings show of the app itself: its name beside BDRC's, and the sample text.
import { t } from "./i18n";

/// The four immeasurables, one line each.
export const PRAYER = [
  "སེམས་ཅན་ཐམས་ཅད་བདེ་བ་དང་བདེ་བའི་རྒྱུ་དང་ལྡན་པར་གྱུར་ཅིག །",
  "སྡུག་བསྔལ་དང་སྡུག་བསྔལ་གྱི་རྒྱུ་དང་བྲལ་བར་གྱུར་ཅིག །",
  "སྡུག་བསྔལ་མེད་པའི་བདེ་བ་དམ་པ་དང་མི་འབྲལ་བར་གྱུར་ཅིག །",
  "ཉེ་རིང་ཆགས་སྡང་གཉིས་དང་བྲལ་བའི་བཏང་སྙོམས་ཚད་མེད་པ་ལ་གནས་པར་གྱུར་ཅིག །",
];

/// The first line on two rows, for the previews in the settings.
export const SAMPLE = {
  unicode: ["སེམས་ཅན་ཐམས་ཅད་བདེ་བ་དང་", "བདེ་བའི་རྒྱུ་དང་ལྡན་པར་གྱུར་ཅིག །"],
  wylie: ["sems can thams cad bde ba dang", "bde ba'i rgyu dang ldan par gyur cig /"],
};

export const SUCCESS_ICON =
  '<svg class="tick" aria-hidden="true" viewBox="0 0 48 48"><circle cx="24" cy="24" r="22"/><path d="M14.5 24.8 21 31.3 34 17.6"/></svg>';

/// The app's icon and name with BDRC's knot under it. The only text set in BDRC's typeface.
export function lockup(): HTMLElement {
  const box = document.createElement("div");
  box.className = "lockup";
  box.innerHTML = '<img src="app-icon.png" alt=""><div><strong>Tibetan Screen OCR</strong><span class="by"><i class="knot"></i><span></span></span></div>';
  box.querySelector(".by span")!.textContent = t("brand.by");
  return box;
}

/// A line split after each tsheg, so the guide can bring the text in syllable by syllable.
export const syllables = (line: string): string[] => line.match(/[^་\s]+་?\s?/g) ?? [line];

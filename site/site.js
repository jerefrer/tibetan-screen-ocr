// The demonstration (drag over the page, get its text) and the download links. The page works without it.
"use strict";

/* ---- The page's text, one [Tibetan, Wylie] pair for each syllable ---- */
const LINES = [
  ["སེམས་ཅན་ཐམས་ཅད་བདེ་བ་དང་བདེ་བའི་རྒྱུ་དང་ལྡན་པར་གྱུར་ཅིག", "sems can thams cad bde ba dang bde ba'i rgyu dang ldan par gyur cig"],
  ["སྡུག་བསྔལ་དང་སྡུག་བསྔལ་གྱི་རྒྱུ་དང་བྲལ་བར་གྱུར་ཅིག", "sdug bsngal dang sdug bsngal gyi rgyu dang bral bar gyur cig"],
  ["སྡུག་བསྔལ་མེད་པའི་བདེ་བ་དམ་པ་དང་མི་འབྲལ་བར་གྱུར་ཅིག", "sdug bsngal med pa'i bde ba dam pa dang mi 'bral bar gyur cig"],
  ["ཉེ་རིང་ཆགས་སྡང་གཉིས་དང་བྲལ་བའི་བཏང་སྙོམས་ཚད་མེད་པ་ལ་གནས་པར་གྱུར་ཅིག", "nye ring chags sdang gnyis dang bral ba'i btang snyoms tshad med pa la gnas par gyur cig"],
];
const TOKENS = LINES.flatMap(([tibetan, wylie]) => {
  const latin = wylie.split(" ");
  const syllables = tibetan.split("་").map((s, i, all) => [i < all.length - 1 ? s + "་" : s + " ", latin[i]]);
  return [...syllables, ["། ", "/"]];
});

const $ = (id) => document.getElementById(id);
const leaf = $("leaf");
const corners = $("corners");
const pill = $("pill");
const still = matchMedia("(prefers-reduced-motion: reduce)");

const spans = TOKENS.map(([tibetan]) => {
  const span = document.createElement("span");
  // The stroke that ends a phrase stays on the line of its last word.
  span.textContent = tibetan.replace(/ $/, tibetan.startsWith("།") ? " " : "\u00a0");
  return span;
});
$("page-text").replaceChildren(...spans);

/* ---- From a rectangle to text ---- */
/// The syllables whose middle is inside `box`, one array for each line of the page.
function rowsIn(box) {
  const rows = [];
  let bottom = -Infinity;
  spans.forEach((span, i) => {
    const r = span.getBoundingClientRect();
    const x = r.left + r.width / 2;
    const y = r.top + r.height / 2;
    if (x < box.left || x > box.right || y < box.top || y > box.bottom) return;
    if (y > bottom) rows.push([]);
    bottom = Math.max(bottom, r.bottom - r.height * 0.25);
    rows.at(-1).push(i);
  });
  return rows;
}

let captured = null;
function showText(fresh) {
  const out = $("out");
  if (!captured) return;
  if (!captured.length) {
    out.replaceChildren(Object.assign(document.createElement("span"), { className: "hint", textContent: "No text there. Drag over a few words." }));
    return;
  }
  const choice = new FormData($("choices"));
  const wylie = choice.get("script") === "wylie";
  let lines = captured.map((row) => row.map((i) => (wylie ? TOKENS[i][1] + " " : TOKENS[i][0])).join("").trim());
  if (choice.get("lines") === "join") lines = [lines.join(wylie ? " " : "").replace(/།(?=[^\s།])/g, "། ")];
  out.replaceChildren(...lines.map((text) => {
    const line = document.createElement("span");
    const words = document.createElement("mark");
    words.textContent = text;
    words.className = fresh ? "fresh" : "";
    if (wylie) line.className = "wylie";
    else line.lang = "bo";
    line.append(words);
    return line;
  }));
}
$("choices").addEventListener("change", () => showText(false));

/* ---- The selection and the pill ---- */
let run = 0; // Each capture or demonstration cancels the one before.
const wait = (ms) => new Promise((done) => setTimeout(done, ms));

function drawSelection(box) {
  const page = leaf.getBoundingClientRect();
  corners.hidden = false;
  Object.assign(corners.style, {
    left: `${box.left - page.left}px`,
    top: `${box.top - page.top}px`,
    width: `${box.right - box.left}px`,
    height: `${box.bottom - box.top}px`,
  });
}

function movePill(x, y) {
  const width = pill.offsetWidth;
  const left = x + 14 + width > innerWidth - 8 ? x - 14 - width : x + 14;
  pill.style.transform = `translate(${Math.max(8, left)}px, ${Math.min(y + 14, innerHeight - 44)}px)`;
}

async function read(box, x, y, mine) {
  const rows = rowsIn(box);
  if (rows.length) {
    pill.hidden = false;
    movePill(x, y);
    await wait(still.matches ? 300 : 950);
    if (mine !== run) return;
  }
  pill.hidden = true;
  corners.hidden = true;
  captured = rows;
  showText(true);
}

let start = null;
let mouse = { x: 0, y: 0 };
const inLeaf = (e) => {
  const page = leaf.getBoundingClientRect();
  return { x: Math.min(Math.max(e.clientX, page.left), page.right), y: Math.min(Math.max(e.clientY, page.top), page.bottom) };
};
const boxOf = (a, b) => ({ left: Math.min(a.x, b.x), right: Math.max(a.x, b.x), top: Math.min(a.y, b.y), bottom: Math.max(a.y, b.y) });

/// The whole line of the page at height `y`, for a click or a tap that did not drag.
function lineAt(y) {
  const line = spans.map((s) => s.getBoundingClientRect()).filter((r) => y >= r.top && y <= r.bottom);
  if (!line.length) return null;
  const middle = line.reduce((a, r) => (Math.abs((r.top + r.bottom) / 2 - y) < Math.abs((a.top + a.bottom) / 2 - y) ? r : a));
  const row = line.filter((r) => Math.abs(r.top - middle.top) < r.height / 3);
  return {
    left: Math.min(...row.map((r) => r.left)) - 6,
    right: Math.max(...row.map((r) => r.right)) + 4,
    top: middle.top + middle.height * 0.08,
    bottom: middle.bottom - middle.height * 0.04,
  };
}

leaf.addEventListener("pointerdown", (e) => {
  if (e.button !== 0) return;
  run += 1;
  pill.hidden = true;
  corners.hidden = true;
  start = inLeaf(e);
  leaf.setPointerCapture(e.pointerId);
});
leaf.addEventListener("pointermove", (e) => {
  if (start) drawSelection(boxOf(start, inLeaf(e)));
});
leaf.addEventListener("pointerup", (e) => {
  if (!start) return;
  const end = inLeaf(e);
  let box = boxOf(start, end);
  start = null;
  if (box.right - box.left < 6 && box.bottom - box.top < 6) box = lineAt(end.y) ?? box;
  drawSelection(box);
  void read(box, e.clientX, e.clientY, run);
});
leaf.addEventListener("pointercancel", () => {
  start = null;
  corners.hidden = true;
});
addEventListener("pointermove", (e) => {
  mouse = { x: e.clientX, y: e.clientY };
  // As in the app: the pill follows the cursor.
  if (!pill.hidden && e.pointerType === "mouse") movePill(mouse.x, mouse.y);
});

/// Draw a selection over the first line, then read it.
async function demonstrate() {
  const mine = (run += 1);
  pill.hidden = true;
  const first = spans[0].getBoundingClientRect();
  const box = lineAt(first.top + first.height / 2);
  if (!still.matches) {
    const began = performance.now();
    for (let t = 0; t < 1; ) {
      await new Promise(requestAnimationFrame);
      if (mine !== run) return;
      t = Math.min(1, (performance.now() - began) / 1000);
      const eased = 1 - (1 - t) ** 3;
      drawSelection({ ...box, right: box.left + (box.right - box.left) * eased, bottom: box.top + (box.bottom - box.top) * Math.min(1, eased * 1.4) });
    }
  }
  drawSelection(box);
  await read(box, box.right - 40, box.bottom, mine);
}
$("show-me").addEventListener("click", () => {
  leaf.scrollIntoView({ block: "nearest" });
  void demonstrate();
});
if (matchMedia("(pointer: coarse)").matches) $("ask").textContent = "Try it here: tap a line, or drag over some words.";

// Once, by itself, when the page's text comes into view and nobody has touched it.
const text = $("page-text");
document.fonts.ready.then(() => {
  $("out").replaceChildren(Object.assign(document.createElement("span"), { className: "hint", textContent: "The text you drag over appears here." }));
  new IntersectionObserver(async (entries, watcher) => {
    if (!entries.some((e) => e.isIntersecting)) return;
    watcher.disconnect();
    await wait(1100);
    if (run === 0) void demonstrate();
  }, { threshold: 0.4 }).observe(text);
});

/* ---- Downloads: straight to the newest release's files ---- */
const system = `${navigator.userAgentData?.platform || navigator.platform} ${navigator.userAgent}`;
const mobile = /iPhone|iPad|Android|Mobile/i.test(system) || (/Mac/i.test(system) && navigator.maxTouchPoints > 1);
const [name, file] = mobile ? [] : /Win/i.test(system) ? ["Windows", "_x64-setup.exe"] : /Mac/i.test(system) ? ["macOS", "_universal.dmg"] : /Linux/i.test(system) ? ["Linux", "_amd64.AppImage"] : [];
const main = document.querySelector("[data-download]");
if (name) {
  main.textContent = `Download for ${name}`;
  main.dataset.asset = file;
} else {
  main.textContent = "See the downloads";
  main.href = "#download";
}
fetch("https://api.github.com/repos/jerefrer/tibetan-screen-ocr/releases/latest")
  .then((r) => (r.ok ? r.json() : Promise.reject(new Error(`GitHub answered ${r.status}`))))
  .then((release) => {
    for (const link of document.querySelectorAll("[data-asset]")) {
      const asset = release.assets.find((a) => a.name.endsWith(link.dataset.asset));
      if (!asset) continue;
      link.href = asset.browser_download_url;
      link.title = `${asset.name}, ${Math.round(asset.size / 1e6)} MB`;
    }
    $("version").textContent = `Version ${release.tag_name.replace(/^v/, "")}`;
  })
  // The links already lead to the release's page.
  .catch((e) => console.warn("Could not look up the newest release:", e.message));

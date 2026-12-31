// The book is read, converted and shown on this computer. Nothing here sends it anywhere.
const $ = (id) => document.getElementById(id);
const PHASES = { probe: "Looking at the file", extract: "Reading the pages", reconstruct: "Finding chapters and paragraphs", pictures: "Cutting out pictures and formulas" };
const LIMIT = 200 * 1024 * 1024;

let worker = null;
let waiting = new Map();
let count = 0;

function show(name) {
  for (const id of ["start", "working", "book"]) $(id).hidden = id !== name;
}

function stop() {
  worker?.terminate();
  worker = null;
  waiting = new Map();
}

function ask(question, value = {}) {
  return new Promise((ok, fail) => {
    const id = ++count;
    waiting.set(id, { ok, fail });
    worker.postMessage({ id, ask: question, ...value });
  });
}

function start() {
  stop();
  const mine = new Worker("worker.js", { type: "module" });
  worker = mine;
  mine.addEventListener("message", ({ data }) => {
    if (worker !== mine) return;
    if (data.phase) {
      $("progress").value = data.fraction;
      $("phase").textContent = PHASES[data.phase] ?? "Working";
      return;
    }
    const answer = waiting.get(data.id);
    waiting.delete(data.id);
    if (data.error) answer?.fail(data.error);
    else answer?.ok(data.value);
  });
  // The browser could not load the converter, or ran out of memory.
  mine.addEventListener("error", () => {
    if (worker !== mine) return;
    for (const { fail } of waiting.values()) fail({ message: "The converter could not run in this browser, or ran out of memory." });
  });
}

function refuse(message) {
  stop();
  show("start");
  $("error").textContent = message;
  $("error").hidden = false;
  $("file").value = "";
}

async function convert(file) {
  $("error").hidden = true;
  if (file.size > LIMIT) return refuse("This file is larger than 200 MB.");
  start();
  const mine = worker;
  $("working-name").textContent = file.name;
  $("progress").removeAttribute("value");
  $("phase").textContent = "Loading the converter";
  show("working");
  $("cancel").focus();
  try {
    const book = await ask("convert", { file, name: file.name });
    if (worker !== mine) return;
    $("title").textContent = book.title;
    document.title = `${book.title} · METABIBLOS`;
    $("theme").replaceChildren(...book.themes.map((t) => new Option(t.name, t.id)));
    checks(book.diagnostics);
    $("note").textContent = "";
    show("book");
    $("reader").src = "reader.html";
  } catch (e) {
    if (worker === mine) refuse(e.message);
  }
}

function checks(found) {
  const list = found.filter((d) => d.severity !== "info");
  $("checks").hidden = !list.length;
  $("checks").querySelector("summary").textContent = `${list.length} thing${list.length === 1 ? "" : "s"} to check`;
  $("checks").querySelector("ul").replaceChildren(
    ...list.map((d) => {
      const item = document.createElement("li");
      item.textContent = `${d.message} ${d.suggestedAction ?? ""}`;
      return item;
    }),
  );
}

async function save(format) {
  const buttons = [$("html"), $("site")];
  for (const b of buttons) b.disabled = true;
  $("note").textContent = "Preparing…";
  try {
    const { bytes, name } = await ask("download", { theme: $("theme").value, format });
    const link = document.createElement("a");
    link.href = URL.createObjectURL(new Blob([bytes], { type: format === "site" ? "application/zip" : "text/html" }));
    link.download = name;
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
    $("note").textContent = `Saved ${name}`;
  } catch (e) {
    $("note").textContent = e.message;
  }
  for (const b of buttons) b.disabled = false;
}

// The sandboxed book page asks for its text and pictures. It has no origin to name.
addEventListener("message", async ({ source, data }) => {
  const reader = $("reader").contentWindow;
  if (!worker || source !== reader || !data) return;
  const tell = (value, move) => reader.postMessage(value, "*", move);
  try {
    if (data.mbb === "empty") tell({ page: await ask("page", { theme: $("theme").value }) });
    if (data.mbb === "picture" && typeof data.value === "string") {
      const { bytes, type } = await ask("picture", { picture: data.value });
      if (bytes) tell({ picture: data.value, bytes: bytes.buffer, type }, [bytes.buffer]);
    }
  } catch (e) {
    $("note").textContent = e.message;
  }
});

$("theme").addEventListener("change", async () => {
  $("reader").contentWindow.postMessage(await ask("style", { theme: $("theme").value }), "*");
});
$("file").addEventListener("change", () => $("file").files[0] && convert($("file").files[0]));
$("html").addEventListener("click", () => save("html"));
$("site").addEventListener("click", () => save("site"));
function reset() {
  stop();
  $("reader").removeAttribute("src");
  $("file").value = "";
  document.title = "METABIBLOS: book to HTML";
  show("start");
  $("file").focus();
}
$("cancel").addEventListener("click", reset);
$("again").addEventListener("click", reset);
addEventListener("dragover", (e) => {
  e.preventDefault();
  $("drop").classList.add("over");
});
addEventListener("dragleave", () => $("drop").classList.remove("over"));
addEventListener("drop", (e) => {
  e.preventDefault();
  $("drop").classList.remove("over");
  if (!$("start").hidden && e.dataTransfer.files[0]) void convert(e.dataTransfer.files[0]);
});

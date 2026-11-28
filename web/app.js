import { neighborhood } from "./neighborhood.js";
import { initialSelection } from "./initial-selection.js";

const $ = id => document.getElementById(id);
const launch = new URLSearchParams(location.search);
const graphOnly = launch.get("graph-only") === "true";
if (graphOnly) {
  document.body.classList.add("graph-only");
  $("source-pane").hidden = true;
  $("splitter").hidden = true;
  $("graph-zed").hidden = false;
}
const kinds = ["calls", "uses_type", "implements", "imports"];
const labelFont = "Menlo, Consolas, monospace";
const labelSize = 13;
const labelContext = document.createElement("canvas").getContext("2d");
labelContext.font = `${labelSize}px ${labelFont}`;

function graphStyle() {
  const css = getComputedStyle(document.documentElement);
  const color = name => css.getPropertyValue(`--${name}`).trim();
  return [
    {
      selector: "node",
      style: {
        label: "data(caption)",
        width: "data(width)",
        height: 38,
        shape: "round-rectangle",
        "background-color": color("graph-node"),
        "border-color": color("graph-border"),
        "border-width": 1,
        color: color("text"),
        "font-family": labelFont,
        "font-size": labelSize,
        "text-halign": "center",
        "text-valign": "center",
        "text-events": "yes",
        "text-metrics": "glyph",
        // Give the cached label texture room for glyph overhang and browser rounding.
        "text-background-padding": 8,
      },
    },
    {
      selector: "node.expandable",
      style: { "border-style": "double", "border-width": 3 },
    },
    {
      selector: "node:parent",
      style: {
        "background-color": color("graph-group"),
        "border-color": color("graph-border"),
        "border-style": "solid",
        "border-width": 1,
        "text-valign": "top",
        "text-margin-y": -8,
        padding: 20,
        "min-width": "data(width)",
      },
    },
    {
      selector: "edge",
      style: {
        "curve-style": "bezier",
        width: "data(width)",
        "target-arrow-shape": "triangle",
        "arrow-scale": 0.85,
        opacity: 0.76,
      },
    },
    ...kinds.map(kind => ({
      selector: `edge[kind = "${kind}"]`,
      style: {
        "line-color": color(kind.replaceAll("_", "-")),
        "target-arrow-color": color(kind.replaceAll("_", "-")),
      },
    })),
    {
      selector: "node.current",
      style: { "border-color": color("focus"), "border-width": 2, "background-color": color("graph-selected") },
    },
    {
      selector: "node.match",
      style: { "border-color": color("graph-match"), "border-width": 2 },
    },
    { selector: "node.focus-root", style: { "border-color": color("graph-match"), "border-width": 3 } },
    { selector: ".muted", style: { opacity: 0.27 } },
    { selector: "edge.emphasized", style: { opacity: 1, width: 3 } },
  ];
}

const appThemeKey = "cgraph-theme";
const systemTheme = matchMedia("(prefers-color-scheme: dark)");

function readAppTheme() {
  try {
    const saved = localStorage.getItem(appThemeKey);
    if (saved === "light" || saved === "dark") return saved;
  } catch {
    // A browser without storage can still follow the system theme.
  }
  return "system";
}

function effectiveTheme(theme) {
  return theme === "system" ? (systemTheme.matches ? "dark" : "light") : theme;
}

let appTheme = readAppTheme();
document.documentElement.dataset.theme = effectiveTheme(appTheme);

const cytoscape = window.cytoscape;
cytoscape.use(window.cytoscapeDagre);
const cy = cytoscape({
  container: $("graph"),
  autounselectify: true,
  minZoom: 0.02,
  maxZoom: 1.35,
  style: graphStyle(),
});

function applyAppTheme() {
  const effective = effectiveTheme(appTheme);
  if (document.documentElement.dataset.theme === effective) return;
  document.documentElement.dataset.theme = effective;
  cy.style().fromJson(graphStyle()).update();
}

const sourceSettingsDialog = $("settings");
const sourceSettingsKey = "cgraph-source-settings";

function normalizeSourceSettings({ font, size, theme }) {
  return {
    font: typeof font === "string" ? font.trim().slice(0, 80) : "",
    size: Number.isInteger(size) && size >= 10 && size <= 32 ? size : 13,
    theme: ["light", "dark"].includes(theme) ? theme : "auto",
  };
}

function readSourceSettings() {
  try {
    return normalizeSourceSettings(JSON.parse(localStorage.getItem(sourceSettingsKey)) ?? {});
  } catch {
    return normalizeSourceSettings({});
  }
}

function applySourceSettings(element, settings) {
  element.style.setProperty("--code-size", `${settings.size}px`);
  const font = settings.font ? `${CSS.escape(settings.font)}, var(--mono)` : "var(--mono)";
  element.style.setProperty("--code-font", font);
  element.dataset.codeTheme = settings.theme;
}

function settingsDraft() {
  return normalizeSourceSettings({
    font: $("settings-font").value,
    size: $("settings-size").valueAsNumber,
    theme: $("settings-theme").value,
  });
}

function updateSettingsPreview() {
  const draft = settingsDraft();
  if (draft.theme === "auto") {
    draft.theme = effectiveTheme($("settings-app-theme").value);
  }
  applySourceSettings($("source-preview"), draft);
}

systemTheme.addEventListener("change", () => {
  if (appTheme === "system") applyAppTheme();
  if (sourceSettingsDialog.open) updateSettingsPreview();
});

let sourceSettings = readSourceSettings();
applySourceSettings($("source"), sourceSettings);

$("settings-open").addEventListener("click", () => {
  $("settings-app-theme").value = appTheme;
  $("settings-font").value = sourceSettings.font;
  $("settings-size").value = sourceSettings.size;
  $("settings-theme").value = sourceSettings.theme;
  updateSettingsPreview();
  sourceSettingsDialog.showModal();
});
$("settings-form").addEventListener("input", updateSettingsPreview);
$("settings-form").addEventListener("submit", event => {
  event.preventDefault();
  const position = sourcePosition();
  appTheme = $("settings-app-theme").value;
  applyAppTheme();
  sourceSettings = settingsDraft();
  applySourceSettings($("source"), sourceSettings);
  scrollSourceTo(position);
  try {
    localStorage.setItem(appThemeKey, appTheme);
    localStorage.setItem(sourceSettingsKey, JSON.stringify(sourceSettings));
  } catch {
    // The settings still apply to this page with storage disabled.
  }
  sourceSettingsDialog.close();
});
$("settings-cancel").addEventListener("click", () => sourceSettingsDialog.close());
sourceSettingsDialog.addEventListener("close", () => $("settings-open").focus());

let graph = { nodes: [], edges: [] };
let nodes = new Map();
const expanded = new Set();
const fileExpanded = new Set();
const fileRoots = new Map();
const fileChildren = new Map();
let focusedFiles = new Set();
let visible = new Set();
let visibleOrder = [];
let projections = new Map();
let selection;
let focusRoot;
const sourceHistoryLimit = 30;
const sourceHistory = [];
let sourceHistoryIndex = -1;
let searchResults = [];
let activeResult = -1;
let fileRequest;
let loadedSource;
let editorRequest;
let toastTimer;

async function request(url, options) {
  const response = await fetch(url, options);
  if (!response.ok) {
    const error = await response.json().catch(() => ({}));
    throw new Error(error.error || response.statusText || "Request failed");
  }
  return response.json();
}

function editorRequestFor(node, name, signal) {
  return request("/api/open-editor", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      path: node.file_path,
      line: node.span.start_line,
      col: node.span.start_col + 1,
      editor: name,
    }),
    signal,
  });
}

function isFileFocus() {
  return !!focusRoot && !focusRoot.parent;
}

function isSymbolFocus() {
  return !!focusRoot?.parent;
}

function activeExpansions() {
  return isFileFocus() ? fileExpanded : expanded;
}

function fileParent(node) {
  if (!node?.parent) return undefined;
  return nodes.get(node.parent)?.file_path === node.file_path ? node.parent : fileRoots.get(node.file_path);
}

function viewParent(node) {
  if (isSymbolFocus()) return node?.parent ? fileRoots.get(node.file_path) : undefined;
  return isFileFocus() ? fileParent(node) : node?.parent;
}

function viewChildren(node) {
  if (!node || isSymbolFocus()) return [];
  return (isFileFocus() ? fileChildren.get(node.id) : node.children) ?? [];
}

function ancestors(id) {
  const result = [];
  for (let parent = viewParent(nodes.get(id)); parent && nodes.has(parent); parent = viewParent(nodes.get(parent))) {
    result.push(parent);
  }
  return result;
}

function shownAs(id) {
  if (isSymbolFocus()) return visible.has(id) ? id : undefined;
  if (projections.has(id)) return projections.get(id);
  const result = visible.has(id) ? id : ancestors(id).find(parent => visible.has(parent));
  projections.set(id, result);
  return result;
}

const labelBounds = {
  includeNodes: false, includeEdges: false, includeOverlays: false,
};

function labelCenter(node) {
  const box = node.renderedBoundingBox(labelBounds);
  return { x: (box.x1 + box.x2) / 2, y: (box.y1 + box.y2) / 2 };
}

function hitsDisclosure(node, position) {
  const width = node.data("disclosureWidth");
  if (!width) return false;
  const box = node.boundingBox(labelBounds);
  const start = (box.x1 + box.x2 - node.data("captionWidth")) / 2;
  return position.x >= start - 5 && position.x <= start + width &&
    position.y >= box.y1 && position.y <= box.y2;
}

function drawGraph({ layout = false, anchor } = {}) {
  const before = anchor && labelCenter(cy.getElementById(anchor));
  const enabled = new Set([...document.querySelectorAll(".edge input:checked")].map(input => input.value));
  const expandedInView = activeExpansions();
  let displayEdges = graph.edges;
  let roots = graph.nodes.filter(node => !node.parent);
  if (focusRoot) {
    const scope = neighborhood(graph, nodes, fileRoots, focusRoot, Number($("focus-depth").value), enabled);
    displayEdges = scope.edges;
    if (isFileFocus()) {
      focusedFiles = scope.ids;
      roots = [...focusedFiles].map(id => nodes.get(id));
    } else {
      const groups = new Map();
      for (const id of scope.ids) {
        const node = nodes.get(id);
        const file = fileRoots.get(node.file_path) ?? id;
        if (!groups.has(file)) groups.set(file, [nodes.get(file)]);
        if (id !== file) groups.get(file).push(node);
      }
      visibleOrder = [...groups.values()].flat();
      visible = new Set(visibleOrder.map(node => node.id));
    }
  }
  if (layout && !isSymbolFocus()) {
    visibleOrder = [];
    const pending = roots.reverse();
    while (pending.length) {
      const node = pending.pop();
      visibleOrder.push(node);
      if (expandedInView.has(node.id)) {
        const children = viewChildren(node);
        for (let i = children.length - 1; i >= 0; i--) {
          const child = nodes.get(children[i]);
          if (child) pending.push(child);
        }
      }
    }
    visible = new Set(visibleOrder.map(node => node.id));
    projections = new Map();
  }
  const edges = new Map();
  for (const edge of displayEdges) {
    if (!enabled.has(edge.kind)) continue;
    const source = shownAs(edge.from);
    const target = shownAs(edge.to);
    const hiddenLoop = source === target && (source !== edge.from || target !== edge.to);
    if (!source || !target || hiddenLoop) continue;
    const key = JSON.stringify([source, target, edge.kind]);
    const previous = edges.get(key);
    if (previous) {
      previous.data.width = Math.min(previous.data.width + 0.35, 3.8);
    } else {
      edges.set(key, {
        group: "edges",
        data: { id: `edge:${key}`, source, target, kind: edge.kind, width: 1.55 },
      });
    }
  }

  cy.batch(() => {
    if (layout) {
      cy.elements().remove();
      cy.add([...visible].map(id => {
        const node = nodes.get(id);
        const marker = viewChildren(node).length ? (expandedInView.has(id) ? "▾  " : "▸  ") : "";
        const caption = marker + (isSymbolFocus() ? node.qualified_name : node.name);
        const parent = viewParent(node);
        const captionWidth = labelContext.measureText(caption).width;
        return {
          group: "nodes",
          classes: id === focusRoot?.id ? "focus-root" : marker ? "expandable" : "",
          data: {
            id,
            parent: visible.has(parent) ? parent : undefined,
            label: node.name,
            caption,
            captionWidth,
            disclosureWidth: marker ? labelContext.measureText(marker).width : 0,
            width: Math.max(94, Math.ceil(captionWidth) + 32),
          },
        };
      }));
    } else {
      cy.edges().remove();
    }
    cy.add([...edges.values()]);
  });

  if (layout && visible.size > 0) {
    cy.layout({
      name: "dagre",
      rankDir: "LR",
      nodeSep: 30,
      rankSep: 68,
      nodeDimensionsIncludeLabels: true,
      animate: false,
      fit: !before,
      padding: 45,
    }).run();
    if (before) {
      const after = labelCenter(cy.getElementById(anchor));
      cy.panBy({ x: before.x - after.x, y: before.y - after.y });
    }
  }
  const scope = focusRoot ? `${focusRoot.qualified_name} · ` : "";
  const summary = `${scope}${visible.size} of ${graph.nodes.length} nodes · ${edges.size} connections`;
  $("graph-count").textContent = summary;
  $("graph-count").title = summary;
  emphasize();
}

function emphasize() {
  const focus = selection?.id;
  const mode = $("direction").value;
  const matches = new Set(searchResults.map(node => shownAs(node.id)));
  const connected = new Set(focus ? [focus] : []);
  const callEdges = cy.edges().filter(edge =>
    edge.data("kind") === "calls" && (
      (mode === "in" && edge.data("target") === focus) ||
      (mode === "out" && edge.data("source") === focus)
    )
  );
  callEdges.forEach(edge => {
    connected.add(edge.data("source"));
    connected.add(edge.data("target"));
  });
  for (const id of [...connected]) {
    for (const parent of ancestors(id)) connected.add(parent);
  }

  cy.batch(() => {
    cy.elements().removeClass("current match muted emphasized");
    for (const node of cy.nodes()) {
      if (node.id() === focus) node.addClass("current");
      if (matches.has(node.id())) node.addClass("match");
      if (focus && mode !== "all" && !connected.has(node.id())) node.addClass("muted");
    }
    if (focus && mode !== "all") {
      cy.edges().difference(callEdges).addClass("muted");
      callEdges.addClass("emphasized");
    }
  });

  const hasChildren = viewChildren(selection).length > 0;
  const expansions = activeExpansions();
  $("expand").disabled = !hasChildren;
  $("reset-graph").disabled = isSymbolFocus() || expansions.size === 0;
  $("focus-graph").disabled = !selection || selection.id === focusRoot?.id;
  $("full-graph").hidden = !focusRoot;
  const open = hasChildren && expansions.has(focus);
  $("expand").textContent = open ? "Collapse" : "Expand";
  const state = hasChildren ? (open ? ", expanded" : ", collapsed") : "";
  const announcement = selection ? selection.qualified_name + state : "";
  if ($("graph-selection").textContent !== announcement) {
    $("graph-selection").textContent = announcement;
  }
}

function saveSourcePosition() {
  const entry = sourceHistory[sourceHistoryIndex];
  if (!entry || entry.id !== selection?.id || $("source-lines").hidden) return;
  entry.position = sourcePosition();
}

function sourceRowHeight() {
  return parseFloat(getComputedStyle($("source-text")).lineHeight);
}

function sourcePosition() {
  const source = $("source");
  return { row: source.scrollTop / sourceRowHeight(), left: source.scrollLeft };
}

function scrollSourceTo({ row, left }) {
  $("source").scrollTo({ top: row * sourceRowHeight(), left });
}

function historyDestination(step) {
  return sourceHistoryIndex + (step < 0 && !selection ? 0 : step);
}

function updateHistoryControls() {
  $("source-back").disabled = !sourceHistory[historyDestination(-1)];
  $("source-forward").disabled = !sourceHistory[historyDestination(1)];
}

function choose(node, { restoreIndex, jump = false, position } = {}) {
  if (graphOnly) {
    if (selection?.id !== node?.id) {
      selection = node;
      prepareZedLink($("graph-zed"), node);
    }
    emphasize();
    return;
  }
  const restoring = restoreIndex !== undefined;
  if (selection?.id !== node?.id || restoring || jump) {
    saveSourcePosition();
    if (restoring) {
      sourceHistoryIndex = restoreIndex;
    } else if (node && (jump || node.id !== sourceHistory[sourceHistoryIndex]?.id)) {
      sourceHistory.splice(sourceHistoryIndex + 1, sourceHistory.length, { id: node.id });
      if (sourceHistory.length > sourceHistoryLimit) sourceHistory.shift();
      sourceHistoryIndex = sourceHistory.length - 1;
    }
    selection = node;
    void showSource(node, restoring ? sourceHistory[sourceHistoryIndex].position : position);
  }
  updateHistoryControls();
  emphasize();
}

function toggle(node) {
  if (!viewChildren(node).length) return;
  const expansions = activeExpansions();
  if (expansions.delete(node.id)) {
    if (ancestors(selection?.id).includes(node.id)) choose(node);
  } else {
    expansions.add(node.id);
  }
  drawGraph({ layout: true, anchor: node.id });
}

function setFocus(node) {
  fileExpanded.clear();
  focusRoot = node;
}

function reveal(node, focus = "graph", navigation) {
  if (!visible.has(node.id)) {
    const inScope = isFileFocus() && focusedFiles.has(fileRoots.get(node.file_path));
    if (focusRoot && !inScope) {
      setFocus(node);
    } else {
      for (const parent of ancestors(node.id)) activeExpansions().add(parent);
    }
    drawGraph({ layout: true });
  }
  choose(node, navigation);
  cy.fit(cy.getElementById(node.id), 72);
  if (focus) $(focus).focus({ preventScroll: true });
}

function moveSourceHistory(step) {
  const index = historyDestination(step);
  const entry = sourceHistory[index];
  if (entry) reveal(nodes.get(entry.id), null, { restoreIndex: index });
}

$("source-back").addEventListener("click", () => moveSourceHistory(-1));
$("source-forward").addEventListener("click", () => moveSourceHistory(1));

function closeSearch() {
  $("matches").hidden = true;
  $("search").setAttribute("aria-expanded", "false");
  $("search").removeAttribute("aria-activedescendant");
  searchResults = [];
  activeResult = -1;
  emphasize();
}

function search() {
  const value = $("search").value.trim().toLowerCase();
  if (!value) {
    closeSearch();
    return;
  }
  const exact = [];
  const partial = [];
  for (const node of graph.nodes) {
    const name = node.name.toLowerCase();
    const qualified = node.qualified_name.toLowerCase();
    if (name === value || qualified === value) exact.push(node);
    else if (qualified.includes(value)) partial.push(node);
  }
  searchResults = exact.concat(partial).slice(0, 14);
  const options = searchResults.map((node, index) => {
    const item = document.createElement("li");
    item.id = `result-${index}`;
    item.role = "option";
    item.textContent = searchResults.some(other => other !== node && other.qualified_name === node.qualified_name)
      ? `${node.qualified_name} · ${node.file_path}:${node.span.start_line}`
      : node.qualified_name;
    item.title = item.textContent;
    item.addEventListener("mousedown", event => event.preventDefault());
    item.addEventListener("click", () => reveal(node));
    return item;
  });
  if (!options.length) {
    const item = document.createElement("li");
    item.className = "no-match";
    item.textContent = "No matching symbols";
    item.role = "option";
    item.setAttribute("aria-disabled", "true");
    options.push(item);
  }
  $("matches").replaceChildren(...options);
  $("matches").hidden = false;
  $("search").setAttribute("aria-expanded", "true");
  activateResult(searchResults.length ? 0 : -1);
  emphasize();
}

function activateResult(index) {
  activeResult = index;
  for (const [position, item] of [...$("matches").children].entries()) {
    item.setAttribute("aria-selected", String(position === index));
  }
  const selected = $("matches").children[index];
  if (selected) {
    $("search").setAttribute("aria-activedescendant", selected.id);
    selected.scrollIntoView({ block: "nearest" });
  } else {
    $("search").removeAttribute("aria-activedescendant");
  }
}

function status(text) {
  $("source-status").textContent = text;
  $("source-status").hidden = !text;
  $("source-lines").hidden = !!text;
}

function linkSourceSymbols(code, file) {
  const definitions = (file.definitions ?? []).map(link => ({ ...link, definition: true }));
  const links = definitions.concat(file.references ?? []).sort((a, b) => a.start - b.start);
  const walker = document.createTreeWalker(code, NodeFilter.SHOW_TEXT);
  let text = walker.nextNode();
  let offset = 0;
  const ranges = [];
  let previousEnd = 0;
  for (const { start, end, target, definition } of links) {
    const destination = nodes.get(target);
    if (!destination || start < previousEnd) continue;
    while (text && offset + text.length <= start) {
      offset += text.length;
      text = walker.nextNode();
    }
    if (!text) break;
    const first = text;
    const firstOffset = start - offset;
    while (text && offset + text.length < end) {
      offset += text.length;
      text = walker.nextNode();
    }
    if (!text) break;
    ranges.push({ first, firstOffset, last: text, lastOffset: end - offset, destination, definition });
    previousEnd = end;
  }

  // Work backwards so splitting a text node preserves offsets for earlier links.
  for (const { first, firstOffset, last, lastOffset, destination, definition } of ranges.reverse()) {
    const range = document.createRange();
    range.setStart(first, firstOffset);
    range.setEnd(last, lastOffset);
    const link = document.createElement("button");
    link.type = "button";
    link.className = "source-link";
    link.dataset.target = destination.id;
    link.dataset.action = definition ? "definition" : "reference";
    link.title = definition ? `Show ${destination.qualified_name} in graph` : `Go to ${destination.qualified_name}`;
    link.append(range.extractContents());
    range.insertNode(link);
  }
}

$("source-text").addEventListener("click", event => {
  const link = event.target.closest("button[data-target]");
  const destination = link && nodes.get(link.dataset.target);
  if (!destination) return;
  const navigation = link.dataset.action === "definition" ? { position: sourcePosition() } : { jump: true };
  reveal(destination, "source", navigation);
});

function prepareZedLink(zed, node) {
  editorRequest?.abort();
  zed.removeAttribute("href");
  zed.removeAttribute("title");
  zed.setAttribute("aria-disabled", "true");
  zed.tabIndex = -1;
  if (!node) return;

  editorRequest = new AbortController();
  const editorSignal = editorRequest.signal;
  editorRequestFor(node, "zed", editorSignal).then(result => {
    if (editorSignal.aborted) return;
    zed.href = result.uri;
    zed.removeAttribute("aria-disabled");
    zed.tabIndex = 0;
  }).catch(error => {
    if (!editorSignal.aborted) zed.title = error.message;
  });
}

async function showSource(node, position) {
  fileRequest?.abort();
  prepareZedLink($("zed"), node);
  setEditorPicker(false);
  $("open-editor").disabled = !node;
  $("file-path").textContent = node?.file_path ?? "Source";
  $("file-path").title = node?.file_path ?? "";
  $("source-count").textContent = "";
  if (!node) {
    status("Select a node to view its source.");
    return;
  }

  fileRequest = new AbortController();
  const signal = fileRequest.signal;
  try {
    if (loadedSource?.path !== node.file_path) {
      status("Loading source…");
      const parameters = new URLSearchParams({ path: node.file_path, references: "true" });
      const file = await request(`/api/file?${parameters}`, { signal });
      if (signal.aborted) return;
      const code = $("source-text").firstElementChild;
      const hljs = window.hljs;
      if (hljs.getLanguage(node.language)) {
        const highlighted = hljs.highlight(file.content, { language: node.language, ignoreIllegals: true }).value;
        code.innerHTML = highlighted.replaceAll("\r", "&#13;");
      }
      if (!hljs.getLanguage(node.language) || code.textContent !== file.content) {
        code.textContent = file.content;
      }
      linkSourceSymbols(code, file);
      $("line-numbers").textContent = Array.from({ length: file.total_lines }, (_, index) => index + 1).join("\n");
      loadedSource = file;
    }
    status("");
    if (loadedSource.analysis_current === false) {
      $("source-mark").hidden = true;
      $("source-count").textContent = "Source changed since analysis. Restart cgraph to update.";
      $("source").scrollTo({ top: 0, left: 0 });
      return;
    }
    const start = Math.min(node.span.start_line, loadedSource.total_lines);
    const end = Math.min(loadedSource.total_lines, Math.max(start, node.span.end_line));
    const mark = $("source-mark");
    mark.hidden = start === 0;
    mark.style.setProperty("--start", start - 1);
    mark.style.setProperty("--height", end - start + 1);
    $("source-count").textContent = start ? `Lines ${start}–${end} of ${loadedSource.total_lines}` : "Empty file";
    scrollSourceTo(position ?? { row: Math.max(0, start - 4), left: 0 });
  } catch (error) {
    if (!signal.aborted) status(error.message);
  }
}

function toast(message, command = "") {
  clearTimeout(toastTimer);
  $("toast-message").textContent = message;
  $("copy-command").value = command;
  $("copy-command").hidden = !command;
  $("toast").hidden = false;
  if (!command) toastTimer = setTimeout(() => { $("toast").hidden = true; }, 4500);
}

const graphCanvas = $("graph");
let previousNodeTap;
let repeatedNodeTap;

cy.on("tap", event => {
  repeatedNodeTap = undefined;
  const previous = previousNodeTap;
  previousNodeTap = undefined;
  if (event.target === cy) {
    graphCanvas.focus({ preventScroll: true });
    choose(undefined);
  } else if (event.target.isNode()) {
    graphCanvas.focus({ preventScroll: true });
    const node = nodes.get(event.target.id());
    if (hitsDisclosure(event.target, event.position)) {
      if (!selection) choose(node);
      toggle(node);
    } else {
      previousNodeTap = node.id;
      if (previous === node.id) repeatedNodeTap = node.id;
      choose(node);
    }
  }
});
cy.on("dbltap", "node", event => {
  if (repeatedNodeTap === event.target.id()) {
    previousNodeTap = undefined;
    toggle(nodes.get(repeatedNodeTap));
  }
});
cy.on("mousemove", event => {
  const target = event.target;
  graphCanvas.style.cursor = target !== cy && target.isNode() && hitsDisclosure(target, event.position)
    ? "pointer" : "";
});

function moveSelection(node) {
  if (!node) return;
  choose(node);
  const point = labelCenter(cy.getElementById(node.id));
  const offset = (value, limit) => Math.min(limit - 28, Math.max(28, value)) - value;
  cy.panBy({ x: offset(point.x, cy.width()), y: offset(point.y, cy.height()) });
}

graphCanvas.addEventListener("keydown", event => {
  if (event.altKey || event.ctrlKey || event.metaKey ||
      !["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", " "].includes(event.key)) return;
  event.preventDefault();
  if (!selection) {
    moveSelection(visibleOrder[0]);
  } else if (isSymbolFocus() && ["ArrowLeft", "ArrowRight"].includes(event.key)) {
    const node = cy.getElementById(selection.id);
    const next = event.key === "ArrowLeft" ? node.parent() : node.children().first();
    moveSelection(nodes.get(next.id()));
  } else if (event.key === " ") {
    if (!event.repeat) toggle(selection);
  } else if (event.key === "ArrowRight") {
    if (activeExpansions().has(selection.id)) moveSelection(nodes.get(viewChildren(selection)[0]));
    else toggle(selection);
  } else if (event.key === "ArrowLeft") {
    if (activeExpansions().has(selection.id)) toggle(selection);
    else moveSelection(nodes.get(viewParent(selection)));
  } else {
    const step = event.key === "ArrowUp" ? -1 : 1;
    moveSelection(visibleOrder[visibleOrder.indexOf(selection) + step]);
  }
});

$("expand").addEventListener("click", () => toggle(selection));
$("fit").addEventListener("click", () => cy.fit(undefined, 45));
$("reset-graph").addEventListener("click", () => {
  const root = ancestors(selection?.id).at(-1);
  activeExpansions().clear();
  if (root) {
    const node = nodes.get(root);
    const position = !graphOnly && node.file_path === selection.file_path ? sourcePosition() : undefined;
    choose(node, { position });
  }
  drawGraph({ layout: true });
  graphCanvas.focus({ preventScroll: true });
});
$("focus-graph").addEventListener("click", () => {
  if (!selection) return;
  setFocus(selection);
  drawGraph({ layout: true });
  graphCanvas.focus({ preventScroll: true });
});
$("full-graph").addEventListener("click", () => {
  setFocus(undefined);
  for (const parent of ancestors(selection?.id)) expanded.add(parent);
  drawGraph({ layout: true });
  graphCanvas.focus({ preventScroll: true });
});

function refreshFocus() {
  drawGraph({ layout: true });
  if (!visible.has(selection?.id)) choose(focusRoot);
}

$("focus-depth").addEventListener("change", () => { if (focusRoot) refreshFocus(); });
$("direction").addEventListener("change", emphasize);
document.querySelector(".edge-filters").addEventListener("change", () => {
  if (focusRoot) refreshFocus();
  else drawGraph();
});

const splitter = $("splitter");
const layout = splitter.parentElement;
const stacked = matchMedia("(max-width: 760px)");
const splitMin = 32;
const splitMax = 74;
let splitDrag;
let graphWidth = $("graph").clientWidth;
let graphHeight = $("graph").clientHeight;

function syncSplitter() {
  splitter.setAttribute("aria-orientation", stacked.matches ? "horizontal" : "vertical");
  splitter.setAttribute("aria-valuemin", splitMin);
  splitter.setAttribute("aria-valuemax", splitMax);
  const pane = $("graph-pane");
  const portion = stacked.matches ? pane.clientHeight / layout.clientHeight : pane.clientWidth / layout.clientWidth;
  splitter.setAttribute("aria-valuenow", Math.round(portion * 100));
}

function resizePanes(percent, vertical = stacked.matches) {
  const size = Math.min(splitMax, Math.max(splitMin, percent));
  layout.style.setProperty(vertical ? "--graph-height" : "--graph-width", `${size}%`);
  splitter.setAttribute("aria-valuenow", Math.round(size));
}

splitter.addEventListener("pointerdown", event => {
  if (event.button !== 0 || splitDrag) return;
  const vertical = stacked.matches;
  const pane = $("graph-pane");
  splitDrag = {
    id: event.pointerId,
    vertical,
    start: vertical ? event.clientY : event.clientX,
    size: vertical ? pane.clientHeight : pane.clientWidth,
  };
  splitter.setPointerCapture(event.pointerId);
  layout.classList.add("resizing");
});
splitter.addEventListener("pointermove", event => {
  if (splitDrag?.id !== event.pointerId) return;
  const { vertical, start, size } = splitDrag;
  const point = vertical ? event.clientY : event.clientX;
  const total = vertical ? layout.clientHeight : layout.clientWidth;
  resizePanes(100 * (size + point - start) / total, vertical);
});
splitter.addEventListener("lostpointercapture", () => {
  splitDrag = undefined;
  layout.classList.remove("resizing");
  if (visible.size) cy.fit(undefined, 36);
});
splitter.addEventListener("keydown", event => {
  const [back, forward] = stacked.matches ? ["ArrowUp", "ArrowDown"] : ["ArrowLeft", "ArrowRight"];
  const current = Number(splitter.getAttribute("aria-valuenow"));
  const positions = { [back]: current - 4, [forward]: current + 4, Home: splitMin, End: splitMax };
  if (!Object.hasOwn(positions, event.key)) return;
  event.preventDefault();
  resizePanes(positions[event.key]);
});
stacked.addEventListener("change", syncSplitter);
syncSplitter();
new ResizeObserver(([entry]) => {
  const { width, height } = entry.contentRect;
  cy.resize();
  if (visible.size) {
    if (splitDrag) {
      cy.panBy({ x: (width - graphWidth) / 2, y: (height - graphHeight) / 2 });
    } else {
      cy.fit(undefined, 36);
    }
  }
  graphWidth = width;
  graphHeight = height;
}).observe($("graph"));

$("search").addEventListener("input", search);
$("search").addEventListener("focus", search);
$("search").addEventListener("blur", closeSearch);
$("search").addEventListener("keydown", event => {
  if (event.key === "Escape") {
    closeSearch();
    return;
  }
  if (!searchResults.length) return;
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    event.preventDefault();
    const step = event.key === "ArrowDown" ? 1 : -1;
    activateResult((activeResult + step + searchResults.length) % searchResults.length);
  } else if (event.key === "Enter" && activeResult >= 0) {
    event.preventDefault();
    reveal(searchResults[activeResult]);
  }
});

function setEditorPicker(open) {
  $("editor-options").hidden = !open;
  $("open-editor").setAttribute("aria-expanded", String(open));
}

$("open-editor").addEventListener("click", () => setEditorPicker($("editor-options").hidden));
document.addEventListener("keydown", event => {
  if (event.key !== "Escape" || $("editor-options").hidden) return;
  event.preventDefault();
  setEditorPicker(false);
  $("open-editor").focus();
});
for (const type of ["pointerdown", "focusin"]) {
  document.addEventListener(type, event => {
    if (!$("editor-picker").contains(event.target)) setEditorPicker(false);
  });
}
$("zed").addEventListener("click", event => {
  if (!event.currentTarget.hasAttribute("href")) return;
  setEditorPicker(false);
  $("open-editor").focus();
});

$("neovim").addEventListener("click", async () => {
  if (!selection) return;
  setEditorPicker(false);
  $("open-editor").focus();
  try {
    const result = await editorRequestFor(selection, "neovim");
    if (!result.command) {
      toast("Opened in Neovim.");
    } else {
      const copied = await navigator.clipboard?.writeText(result.command).then(() => true, () => false);
      toast(copied ? "Neovim command copied." : "Copy this command to open in Neovim.", copied ? "" : result.command);
    }
  } catch (error) {
    toast(error.message);
  }
});
$("dismiss").addEventListener("click", () => { $("toast").hidden = true; });
$("copy-command").addEventListener("focus", event => event.target.select());

request("/api/resolver").then(mode => {
  const label = $("resolver-mode");
  label.textContent = mode === "lsp" ? "LSP mode" : "Heuristic mode";
  label.hidden = false;
}).catch(() => {});

try {
  graph = await request("/api/graph");
  nodes = new Map(graph.nodes.map(node => [node.id, node]));
  for (const node of graph.nodes) {
    if (!node.parent) fileRoots.set(node.file_path, node.id);
  }
  for (const node of graph.nodes) {
    const parent = fileParent(node);
    if (!parent) continue;
    if (!fileChildren.has(parent)) fileChildren.set(parent, []);
    fileChildren.get(parent).push(node.id);
  }
  const project = graph.root_path.split("/").filter(Boolean).at(-1) ?? graph.root_path;
  $("project").textContent = project;
  $("project").title = graph.root_path;
  const root = nodes.get(fileRoots.get(launch.get("focus-file")));
  const node = initialSelection(graph.nodes, root, Number(launch.get("focus-line")));
  if (node) for (const parent of ancestors(node.id)) expanded.add(parent);
  drawGraph({ layout: true });
  if (node) reveal(node, null);
  $("graph-status").hidden = !!graph.nodes.length;
  $("graph-status").textContent = "No C, C++, Rust, or Go files found.";
} catch (error) {
  $("graph-status").textContent = error.message;
}

// CADLearn Desktop Studio — zero-build vanilla ES module controller.
// Talks exclusively to in-process Rust Tauri 2 commands via window.__TAURI__.

const tauriCore = window.__TAURI__?.core;
const tauriEvent = window.__TAURI__?.event;
const tauriWindow = window.__TAURI__?.window;

const state = {
  payload: null,              // DesktopSessionPayload (or lesson-only payload from Open .JSON)
  selectedStepId: null,
  dirty: false,
  useDefaultFilter: true,
  allowWin1252: false,
  excludeCommands: new Set(),
  includeCommands: new Set(),
  showHiddenInEditor: true,
  showEpistemicBadges: true,
  includeAppendix: true,
  previewMode: "html",
  svgZoom: 1.0,
  svgViewBox: null,
  leftCollapsed: false,
  rightCollapsed: false,
  templateSnippets: [],
  playing: false,
  playTimer: null,
  playSpeed: 1,
  timelineIndex: -1,
  timelineActive: false,
  timelineIncludeFiltered: false,
  checkpointDiff: null,
  searchQuery: "",
  lastExports: null,
  previewTimer: null,
  prefs: null,
  // Manual overrides preserved across non-destructive command filter reloads.
  manualEdits: emptyManualEdits(),
};

function emptyManualEdits() {
  return {
    title: null,
    subtitle: undefined,
    sectionTitles: new Map(),
    notes: new Map(),
    visibleOverrides: new Map(),
    displayOrder: new Map(),
    attachments: new Map(),
  };
}

const el = {
  workspace: document.getElementById("workspace"),
  dirtyIndicator: document.getElementById("dirty-indicator"),
  statusBar: document.getElementById("status-bar"),
  dropzone: document.getElementById("dropzone"),
  metaLog: document.getElementById("meta-log"),
  metaDxf: document.getElementById("meta-dxf"),
  metaUnits: document.getElementById("meta-units"),
  metaCorr: document.getElementById("meta-corr"),
  metaVerified: document.getElementById("meta-verified"),
  metaUntested: document.getElementById("meta-untested"),
  btnToggleLeft: document.getElementById("btn-toggle-left"),
  btnToggleRight: document.getElementById("btn-toggle-right"),
  btnApplyTemplate: document.getElementById("btn-apply-template"),
  btnSaveTemplate: document.getElementById("btn-save-template"),
  btnZoomSel: document.getElementById("btn-zoom-sel"),
  btnCompareDxf: document.getElementById("btn-compare-dxf"),
  comparePanel: document.getElementById("compare-panel"),
  timelineBar: document.getElementById("timeline-bar"),
  btnTlPrev: document.getElementById("btn-tl-prev"),
  btnTlPlay: document.getElementById("btn-tl-play"),
  btnTlNext: document.getElementById("btn-tl-next"),
  selTlSpeed: document.getElementById("sel-tl-speed"),
  tlScrubber: document.getElementById("tl-scrubber"),
  chkTlFiltered: document.getElementById("chk-tl-filtered"),
  tlStatus: document.getElementById("tl-status"),
  tlNote: document.getElementById("tl-note"),
  chkDefaultFilter: document.getElementById("chk-default-filter"),
  chkWin1252: document.getElementById("chk-win1252"),
  chkShowHidden: document.getElementById("chk-show-hidden"),
  chkBadges: document.getElementById("chk-badges"),
  chkAppendix: document.getElementById("chk-appendix"),
  cmdChips: document.getElementById("cmd-filter-chips"),
  gapsCount: document.getElementById("gaps-count"),
  gapsList: document.getElementById("gaps-list"),
  editorEmpty: document.getElementById("editor-empty"),
  editorContent: document.getElementById("editor-content"),
  recentWrap: document.getElementById("recent-session-wrap"),
  btnRestoreRecent: document.getElementById("btn-restore-recent"),
  inpSearch: document.getElementById("inp-search"),
  searchCount: document.getElementById("search-count"),
  inpTitle: document.getElementById("inp-title"),
  inpSubtitle: document.getElementById("inp-subtitle"),
  stepsContainer: document.getElementById("steps-container"),
  svgInfo: document.getElementById("svg-info"),
  svgStage: document.getElementById("svg-stage"),
  svgHover: document.getElementById("svg-hover"),
  logInfo: document.getElementById("log-info"),
  logMatchInfo: document.getElementById("log-match-info"),
  rawLogViewer: document.getElementById("raw-log-viewer"),
  htmlPreviewFrame: document.getElementById("html-preview-frame"),
  mdPreviewPre: document.getElementById("md-preview-pre"),
  printSheet: document.getElementById("print-sheet"),
  btnExportMd: document.getElementById("btn-export-md"),
  btnExportHtml: document.getElementById("btn-export-html"),
  btnExportJson: document.getElementById("btn-export-json"),
  btnPrintPdf: document.getElementById("btn-print-pdf"),
  splitterLeft: document.getElementById("splitter-left"),
  splitterRight: document.getElementById("splitter-right"),
};

function setStatus(message, tone = "") {
  el.statusBar.textContent = message;
  el.statusBar.className = tone ? `status-bar ${tone}` : "status-bar";
}

function setDirty(flag) {
  state.dirty = flag;
  el.dirtyIndicator.classList.toggle("hidden", !flag);
}

async function invoke(cmd, args = {}) {
  if (!tauriCore?.invoke) {
    throw new Error("Tauri runtime unavailable. Run `cargo run --manifest-path apps/desktop/src-tauri/Cargo.toml`.");
  }
  return tauriCore.invoke(cmd, args);
}

async function confirmDiscardIfDirty(actionLabel) {
  if (!state.dirty) return true;
  try {
    return await invoke("confirm_discard_cmd", {
      message: `Discard unsaved edits before ${actionLabel}?`,
    });
  } catch {
    return window.confirm(`Discard unsaved edits before ${actionLabel}?`);
  }
}

function applyManualEditsToLesson(lesson) {
  const m = state.manualEdits;
  if (m.title !== null) lesson.title = m.title;
  if (m.subtitle !== undefined) lesson.subtitle = m.subtitle;
  for (const sec of lesson.sections) {
    if (m.sectionTitles.has(sec.section_id)) {
      sec.title = m.sectionTitles.get(sec.section_id);
    }
  }
  for (const step of lesson.steps) {
    if (m.notes.has(step.step_id)) {
      step.instructor_note = m.notes.get(step.step_id);
    }
    if (m.visibleOverrides.has(step.step_id)) {
      step.visible = m.visibleOverrides.get(step.step_id);
    }
    if (m.displayOrder.has(step.step_id)) {
      step.display_order = m.displayOrder.get(step.step_id);
    }
    if (m.attachments.has(step.step_id)) {
      step.attachments = m.attachments.get(step.step_id);
    }
  }
}

function applyPaneWidths(leftW, rightW) {
  const l = Math.min(420, Math.max(220, Math.round(leftW)));
  const r = Math.min(640, Math.max(300, Math.round(rightW)));
  document.documentElement.style.setProperty("--pane-left-w", `${l}px`);
  document.documentElement.style.setProperty("--pane-right-w", `${r}px`);
  if (state.prefs) {
    state.prefs.pane_left_w = l;
    state.prefs.pane_right_w = r;
  }
}

function applyPaneLayout() {
  el.workspace.classList.toggle("left-collapsed", state.leftCollapsed);
  el.workspace.classList.toggle("right-collapsed", state.rightCollapsed);
  el.btnToggleLeft.classList.toggle("active", !state.leftCollapsed);
  el.btnToggleRight.classList.toggle("active", !state.rightCollapsed);
  if (state.prefs) {
    state.prefs.pane_left_collapsed = state.leftCollapsed;
    state.prefs.pane_right_collapsed = state.rightCollapsed;
  }
}

function persistPrefs() {
  if (!tauriCore?.invoke) return;
  const prefs = {
    last_log_path: state.payload?.log_path || state.prefs?.last_log_path || null,
    last_dxf_path: state.payload?.dxf_path || state.prefs?.last_dxf_path || null,
    last_lesson_path: state.prefs?.last_lesson_path || null,
    pane_left_w: state.prefs?.pane_left_w ?? 272,
    pane_right_w: state.prefs?.pane_right_w ?? 440,
    use_default_filter: state.useDefaultFilter,
    show_epistemic_badges: state.showEpistemicBadges,
    include_non_active_appendix: state.includeAppendix,
    pane_left_collapsed: state.leftCollapsed,
    pane_right_collapsed: state.rightCollapsed,
  };
  state.prefs = prefs;
  invoke("save_prefs_cmd", { prefs }).catch(() => {});
}

async function initPrefs() {
  if (!tauriCore?.invoke) return;
  try {
    const prefs = await invoke("load_prefs_cmd");
    state.prefs = prefs;
    state.useDefaultFilter = prefs.use_default_filter;
    state.showEpistemicBadges = prefs.show_epistemic_badges;
    state.includeAppendix = prefs.include_non_active_appendix;
    state.leftCollapsed = Boolean(prefs.pane_left_collapsed);
    state.rightCollapsed = Boolean(prefs.pane_right_collapsed);
    el.chkDefaultFilter.checked = state.useDefaultFilter;
    el.chkBadges.checked = state.showEpistemicBadges;
    el.chkAppendix.checked = state.includeAppendix;
    applyPaneWidths(prefs.pane_left_w, prefs.pane_right_w);
    applyPaneLayout();
    if (prefs.last_log_path) {
      el.recentWrap.classList.remove("hidden");
      const base = prefs.last_log_path.split(/[\\/]/).pop();
      el.btnRestoreRecent.textContent = base || prefs.last_log_path;
      el.btnRestoreRecent.title = prefs.last_log_path;
    }
  } catch {
    // Ignore missing/unreadable prefs on first launch.
  }
}

async function loadSession(logPath, dxfPath, preserveEdits = false) {
  if (!preserveEdits && !(await confirmDiscardIfDirty("opening another session"))) return;
  setStatus(`Loading session: ${logPath}`);
  try {
    const payload = await invoke("load_session_cmd", {
      request: {
        log_path: logPath,
        dxf_path: dxfPath || null,
        use_default_filter: state.useDefaultFilter,
        exclude_commands: Array.from(state.excludeCommands),
        include_commands: Array.from(state.includeCommands),
        allow_win1252: state.allowWin1252,
      },
    });
    if (!preserveEdits) {
      state.manualEdits = emptyManualEdits();
      setDirty(false);
    } else {
      applyManualEditsToLesson(payload.lesson);
    }
    state.payload = payload;
    const prevSelected = preserveEdits ? state.selectedStepId : null;
    const keepSelected = prevSelected && payload.lesson.steps.some((s) => s.step_id === prevSelected);
    const firstActive = payload.lesson.steps.find((s) => s.visible) || payload.lesson.steps[0];
    state.selectedStepId = keepSelected ? prevSelected : (firstActive?.step_id ?? null);
    if (!preserveEdits) {
      state.svgZoom = 1.0;
      state.timelineIndex = -1;
      state.timelineActive = false;
      state.checkpointDiff = null;
      stopPlayback();
    }
    renderAll();
    await refreshExports();
    persistPrefs();
    setStatus(
      `Loaded ${payload.lesson.steps.length} steps` +
        (payload.scene ? ` · ${payload.scene.entities.length} DXF entities correlated` : " · command log only"),
      "ok"
    );
  } catch (err) {
    setStatus(`Load failed: ${err}`, "error");
  }
}

async function loadSampleSession() {
  if (!(await confirmDiscardIfDirty("loading the sample"))) return;
  setStatus("Loading AutoCAD 2027 s01 sample");
  try {
    const payload = await invoke("load_sample_session_cmd");
    state.manualEdits = emptyManualEdits();
    state.useDefaultFilter = true;
    state.excludeCommands.clear();
    state.includeCommands.clear();
    el.chkDefaultFilter.checked = true;
    state.payload = payload;
    const firstActive = payload.lesson.steps.find((s) => s.visible) || payload.lesson.steps[0];
    state.selectedStepId = firstActive?.step_id ?? null;
    state.svgZoom = 1.0;
    state.timelineIndex = -1;
    state.timelineActive = false;
    state.checkpointDiff = null;
    stopPlayback();
    setDirty(false);
    renderAll();
    await refreshExports();
    setStatus(
      `Loaded AutoCAD 2027 sample (${payload.lesson.steps.length} steps, ${payload.scene?.entities.length ?? 0} DXF entities)`,
      "ok"
    );
  } catch (err) {
    setStatus(`Sample load failed: ${err}`, "error");
  }
}

async function openLessonJson(path) {
  if (!(await confirmDiscardIfDirty("opening a saved lesson"))) return;
  setStatus(`Opening lesson IR: ${path}`);
  try {
    const lesson = await invoke("open_lesson_json_cmd", { path });
    state.manualEdits = emptyManualEdits();
    state.payload = {
      log_path: "",
      dxf_path: null,
      lesson,
      scene: null,
      scene_svg: null,
      step_handles: {},
      candidate_handles: {},
      raw_lines: [],
      observed_commands: Array.from(new Set(lesson.steps.map((s) => s.command))).sort(),
      default_filtered_commands: [],
    };
    const firstActive = lesson.steps.find((s) => s.visible) || lesson.steps[0];
    state.selectedStepId = firstActive?.step_id ?? null;
    state.svgZoom = 1.0;
    if (state.prefs) state.prefs.last_lesson_path = path;
    setDirty(false);
    renderAll();
    await refreshExports();
    persistPrefs();
    setStatus(`Opened saved lesson (${lesson.steps.length} steps) — attach original .LOG/.DXF to inspect raw lines or geometry`, "ok");
  } catch (err) {
    setStatus(`Open lesson failed: ${err}`, "error");
  }
}

function buildRenderRequest() {
  return {
    lesson: state.payload.lesson,
    scene: state.payload.scene,
    show_epistemic_badges: state.showEpistemicBadges,
    include_non_active_appendix: state.includeAppendix,
    embed_svg: true,
  };
}

async function refreshExports() {
  if (!state.payload) return;
  try {
    const rendered = await invoke("render_exports_cmd", { request: buildRenderRequest() });
    state.lastExports = rendered;
    el.htmlPreviewFrame.srcdoc = rendered.html;
    el.mdPreviewPre.textContent = rendered.markdown;
  } catch (err) {
    setStatus(`Preview render failed: ${err}`, "error");
  }
}

function scheduleExportRefresh() {
  clearTimeout(state.previewTimer);
  state.previewTimer = setTimeout(() => {
    refreshExports();
  }, 180);
}

function renderAll() {
  const hasSession = Boolean(state.payload);
  el.btnExportMd.disabled = !hasSession;
  el.btnExportHtml.disabled = !hasSession;
  el.btnExportJson.disabled = !hasSession;
  el.btnPrintPdf.disabled = !hasSession;
  el.btnApplyTemplate.disabled = !hasSession;
  el.btnSaveTemplate.disabled = !hasSession;
  el.editorEmpty.classList.toggle("hidden", hasSession);
  el.editorContent.classList.toggle("hidden", !hasSession);
  el.timelineBar.classList.toggle("hidden", !hasSession);
  if (!hasSession) return;

  renderMetadata();
  renderFilterChips();
  renderGaps();
  renderEditor();
  renderSvg();
  renderRawLog();
  renderTimeline();
  highlightSelectedStep();
  renderComparePanel();
  applySearchFilter();
}

function renderMetadata() {
  const { lesson, scene } = state.payload;
  if (lesson.source_log) {
    el.metaLog.textContent = `${lesson.source_log.file_name} (${lesson.source_log.byte_len} B · ${lesson.source_log.sha256.slice(0, 10)})`;
  } else {
    el.metaLog.textContent = state.payload.log_path || "None (loaded from .JSON)";
  }
  if (lesson.source_dxf) {
    el.metaDxf.textContent = `${lesson.source_dxf.file_name} (${lesson.source_dxf.byte_len} B)`;
  } else {
    el.metaDxf.textContent = "None";
  }
  if (!scene) {
    el.metaUnits.textContent = "Not loaded";
  } else if (scene.units.status === "known") {
    el.metaUnits.textContent = `${scene.units.unit_name} ($INSUNITS=${scene.units.insunits_code})`;
  } else if (scene.units.status === "conflicting") {
    el.metaUnits.textContent = `Conflicting ($INSUNITS=${scene.units.insunits_code})`;
  } else {
    el.metaUnits.textContent = "Unknown";
  }
  el.metaCorr.textContent =
    lesson.geometry_correlation_status === "correlated" ? "Correlated with DXF" : "Command log only";
  const v = lesson.verification;
  if (v?.tested_versions?.length) {
    el.metaVerified.textContent = v.tested_versions.join(", ");
    el.metaVerified.title = v.capture_notes || "";
  } else {
    el.metaVerified.textContent = lesson.autocad_verified ? "Calibrated (legacy flag)" : "None";
    el.metaVerified.title = "";
  }
  el.metaUntested.textContent = v?.untested_target_versions?.length
    ? `${v.untested_target_versions.join(", ")} (pending capture)`
    : "—";
}

function isCommandFiltered(cmd) {
  if (state.includeCommands.has(cmd)) return false;
  if (state.excludeCommands.has(cmd)) return true;
  if (state.useDefaultFilter && state.payload.default_filtered_commands.includes(cmd)) {
    return true;
  }
  return false;
}

function renderFilterChips() {
  el.cmdChips.innerHTML = "";
  el.cmdChips.classList.remove("muted");
  const canRefilter = Boolean(state.payload.log_path);
  const cmds = state.payload.observed_commands;
  if (!cmds.length) {
    el.cmdChips.textContent = "No commands parsed";
    return;
  }
  for (const cmd of cmds) {
    const filtered = isCommandFiltered(cmd);
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = filtered ? "cmd-chip filtered" : "cmd-chip";
    btn.textContent = cmd;
    btn.disabled = !canRefilter;
    btn.title = canRefilter
      ? (filtered ? `Include ${cmd}` : `Filter out ${cmd}`)
      : "Open original .LOG to re-run command filters";
    btn.addEventListener("click", () => {
      const inDefaults = state.payload.default_filtered_commands.includes(cmd);
      if (filtered) {
        state.excludeCommands.delete(cmd);
        if (inDefaults) state.includeCommands.add(cmd);
      } else {
        state.includeCommands.delete(cmd);
        state.excludeCommands.add(cmd);
      }
      loadSession(state.payload.log_path, state.payload.dxf_path, true);
    });
    el.cmdChips.appendChild(btn);
  }
}

function renderGaps() {
  const gaps = state.payload.lesson.gaps;
  el.gapsCount.textContent = String(gaps.length);
  el.gapsList.innerHTML = "";
  if (!gaps.length) {
    const li = document.createElement("li");
    li.className = "muted";
    li.textContent = "No gaps reported";
    el.gapsList.appendChild(li);
    return;
  }
  for (const gap of gaps) {
    const li = document.createElement("li");
    const code = document.createElement("code");
    code.textContent = gap.code;
    li.appendChild(code);
    li.appendChild(document.createTextNode(`: ${gap.message}`));
    el.gapsList.appendChild(li);
  }
}

function badgeMeta(tag) {
  switch (tag) {
    case "observed_log":
      return ["badge-observed", "Observed"];
    case "established_geometry":
      return ["badge-geometry", "Geometry"];
    case "inferred":
      return ["badge-inferred", "Inferred"];
    default:
      return ["badge-unknown", "Unknown"];
  }
}

function makeMatchStatusBadge(status) {
  switch (status) {
    case "confirmed":
      return Object.assign(document.createElement("span"), { className: "badge badge-geometry", textContent: "Confirmed" });
    case "partially_matched":
      return Object.assign(document.createElement("span"), { className: "badge badge-partial", textContent: "Partially Matched" });
    case "ambiguous":
      return Object.assign(document.createElement("span"), { className: "badge badge-ambiguous", textContent: "Ambiguous" });
    case "unmatched":
      return Object.assign(document.createElement("span"), { className: "badge badge-unknown", textContent: "Unmatched" });
    case "unverified":
      return Object.assign(document.createElement("span"), { className: "badge badge-unverified", textContent: "Unverified" });
    default:
      return null;
  }
}

function activateRightTab(tabName) {
  document.querySelectorAll(".tab").forEach((t) => {
    const active = t.dataset.tab === tabName;
    t.classList.toggle("active", active);
    t.setAttribute("aria-selected", String(active));
  });
  document.querySelectorAll(".tab-panel").forEach((p) => {
    p.classList.toggle("active", p.id === `tab-${tabName}`);
  });
}

function syncTimelineToSelection() {
  const tlIdx = getTimelineSteps().findIndex((s) => s.step_id === state.selectedStepId);
  if (tlIdx >= 0) state.timelineIndex = tlIdx;
  renderTimeline();
}

function jumpToLog(step) {
  if (state.rightCollapsed) {
    state.rightCollapsed = false;
    applyPaneLayout();
    persistPrefs();
  }
  state.selectedStepId = step.step_id;
  state.timelineActive = false;
  syncTimelineToSelection();
  activateRightTab("log");
  highlightSelectedStep();
}

function makeBadge(tag) {
  const [cls, text] = badgeMeta(tag);
  const span = document.createElement("span");
  span.className = `badge ${cls}`;
  span.textContent = text;
  return span;
}

function stepMatchesQuery(step, q) {
  if (!q) return true;
  const hay = [
    step.step_id,
    step.command,
    step.auto_summary,
    step.instructor_note || "",
    ...step.parameters.map((p) => `${p.label} ${p.value}`),
    ...step.geometry_refs,
  ].join(" ").toLowerCase();
  return hay.includes(q);
}

function renderEditor() {
  const lesson = state.payload.lesson;
  const q = state.searchQuery.trim().toLowerCase();
  el.inpTitle.value = lesson.title;
  el.inpSubtitle.value = lesson.subtitle ?? "";
  el.stepsContainer.innerHTML = "";

  const stepMap = new Map(lesson.steps.map((s) => [s.step_id, s]));
  const rendered = new Set();

  const sections = lesson.sections
    .map((sec, idx) => {
      const steps = sec.step_ids
        .map((id) => stepMap.get(id))
        .filter((s) => s && (state.showHiddenInEditor || s.visible) && stepMatchesQuery(s, q))
        .sort((a, b) => a.display_order - b.display_order);
      return { sec, idx, steps };
    })
    .filter((g) => g.steps.length > 0)
    .sort((a, b) => a.steps[0].display_order - b.steps[0].display_order || a.idx - b.idx);

  let visibleCounter = 0;
  let shownCount = 0;

  const appendSection = (secObj, numLabel, epistemic, steps) => {
    const secEl = document.createElement("div");
    secEl.className = "section-block";

    const head = document.createElement("div");
    head.className = "section-head-row";

    if (secObj) {
      const idxSpan = document.createElement("span");
      idxSpan.className = "section-index";
      idxSpan.textContent = `${numLabel}.`;
      const titleInp = document.createElement("input");
      titleInp.type = "text";
      titleInp.className = "section-title-input";
      titleInp.value = secObj.title;
      titleInp.ariaLabel = `Section ${numLabel} title`;
      titleInp.addEventListener("input", () => {
        secObj.title = titleInp.value;
        state.manualEdits.sectionTitles.set(secObj.section_id, titleInp.value);
        setDirty(true);
        scheduleExportRefresh();
      });
      head.append(idxSpan, titleInp);
    } else {
      const span = document.createElement("span");
      span.className = "panel-title";
      span.textContent = "Unassigned and non-active commands";
      head.appendChild(span);
    }
    if (epistemic) head.appendChild(makeBadge(epistemic));
    secEl.appendChild(head);

    for (const step of steps) {
      rendered.add(step.step_id);
      shownCount += 1;
      if (step.visible) visibleCounter += 1;
      secEl.appendChild(renderStepCard(step, step.visible ? visibleCounter : null));
    }
    el.stepsContainer.appendChild(secEl);
  };

  sections.forEach((g, i) => {
    appendSection(g.sec, i + 1, g.sec.epistemic, g.steps);
  });

  const remaining = lesson.steps
    .filter((s) => !rendered.has(s.step_id) && (state.showHiddenInEditor || s.visible) && stepMatchesQuery(s, q))
    .sort((a, b) => a.display_order - b.display_order);
  if (remaining.length) {
    appendSection(null, "", null, remaining);
  }

  el.searchCount.textContent = q ? `${shownCount} step match${shownCount === 1 ? "" : "es"}` : `${lesson.steps.length} total`;
}

function renderStepCard(step, displayNum) {
  const card = document.createElement("article");
  card.className = "step-card";
  card.dataset.stepId = step.step_id;
  if (!step.visible) card.classList.add("hidden-step");
  if (step.step_id === state.selectedStepId) card.classList.add("selected");

  card.addEventListener("click", (ev) => {
    if (ev.target.closest("button, textarea, input, select")) return;
    state.selectedStepId = step.step_id;
    state.timelineActive = false;
    syncTimelineToSelection();
    highlightSelectedStep();
  });

  const top = document.createElement("div");
  top.className = "step-top";

  const titleRow = document.createElement("div");
  titleRow.className = "step-title-row";

  if (displayNum !== null) {
    const num = document.createElement("span");
    num.className = "step-num";
    num.textContent = `Step ${displayNum}`;
    titleRow.appendChild(num);
  }

  const cmd = document.createElement("span");
  cmd.className = "cmd-tag";
  cmd.textContent = step.command;
  titleRow.appendChild(cmd);
  titleRow.appendChild(makeBadge(step.epistemic));
  const matchBadge = makeMatchStatusBadge(step.match_status);
  if (matchBadge) titleRow.appendChild(matchBadge);

  if (step.lifecycle !== "active") {
    const lc = document.createElement("span");
    lc.className = "badge badge-lifecycle";
    lc.textContent = step.lifecycle.replaceAll("_", " ");
    titleRow.appendChild(lc);
  }

  const actions = document.createElement("div");
  actions.className = "step-actions";

  const btnUp = document.createElement("button");
  btnUp.type = "button";
  btnUp.className = "btn-xs";
  btnUp.textContent = "↑";
  btnUp.title = "Move step up";
  btnUp.addEventListener("click", () => moveStep(step.step_id, -1));

  const btnDown = document.createElement("button");
  btnDown.type = "button";
  btnDown.className = "btn-xs";
  btnDown.textContent = "↓";
  btnDown.title = "Move step down";
  btnDown.addEventListener("click", () => moveStep(step.step_id, 1));

  const btnVis = document.createElement("button");
  btnVis.type = "button";
  btnVis.className = step.visible ? "btn-xs active" : "btn-xs";
  btnVis.textContent = step.visible ? "Visible" : "Hidden";
  btnVis.addEventListener("click", () => {
    step.visible = !step.visible;
    state.manualEdits.visibleOverrides.set(step.step_id, step.visible);
    setDirty(true);
    renderEditor();
    highlightSelectedStep();
    scheduleExportRefresh();
  });

  actions.append(btnUp, btnDown, btnVis);
  top.append(titleRow, actions);
  card.appendChild(top);

  const summary = document.createElement("div");
  summary.className = "step-summary";
  summary.textContent = step.auto_summary;
  card.appendChild(summary);

  const src = document.createElement("div");
  src.className = "step-source";
  src.textContent = `${step.step_id} · `;
  const jumpBtn = document.createElement("button");
  jumpBtn.type = "button";
  jumpBtn.className = "link-btn";
  jumpBtn.textContent = `lines ${step.line_start}–${step.line_end}`;
  jumpBtn.title = "Jump to raw command log lines";
  jumpBtn.addEventListener("click", (ev) => {
    ev.stopPropagation();
    jumpToLog(step);
  });
  src.appendChild(jumpBtn);
  card.appendChild(src);

  if (step.match_explanation) {
    const rat = document.createElement("div");
    rat.className = "match-rationale";
    rat.textContent = step.match_explanation;
    card.appendChild(rat);
  }
  if (step.candidate_handles?.length) {
    const candDiv = document.createElement("div");
    candDiv.className = "match-rationale";
    candDiv.textContent = `Ambiguous candidates: ${step.candidate_handles.join(", ")}`;
    card.appendChild(candDiv);
  }
  if (step.explanation) {
    const expBox = document.createElement("div");
    expBox.className = "ai-explanation";
    const head = document.createElement("strong");
    head.textContent = `Explanation (${step.explanation.provider_label} · ${step.explanation.status}): `;
    expBox.append(head, document.createTextNode(step.explanation.prose));
    const actRow = document.createElement("div");
    actRow.className = "ai-explanation-actions";
    const btnAcc = document.createElement("button");
    btnAcc.type = "button";
    btnAcc.className = "btn-xs";
    btnAcc.textContent = "Accept";
    btnAcc.addEventListener("click", (ev) => {
      ev.stopPropagation();
      step.explanation.status = "accepted";
      setDirty(true);
      renderEditor();
      scheduleExportRefresh();
    });
    const btnRej = document.createElement("button");
    btnRej.type = "button";
    btnRej.className = "btn-xs";
    btnRej.textContent = "Reject";
    btnRej.addEventListener("click", (ev) => {
      ev.stopPropagation();
      step.explanation.status = "rejected";
      setDirty(true);
      renderEditor();
      scheduleExportRefresh();
    });
    actRow.append(btnAcc, btnRej);
    expBox.appendChild(actRow);
    card.appendChild(expBox);
  }

  if (step.parameters.length) {
    const pills = document.createElement("div");
    pills.className = "param-pills";
    for (const p of step.parameters) {
      const pill = document.createElement("span");
      pill.className = "param-pill";
      pill.textContent = `${p.label}: ${p.value}`;
      pills.appendChild(pill);
    }
    card.appendChild(pills);
  }

  if (step.geometry_refs.length) {
    const ul = document.createElement("ul");
    ul.className = "geom-list";
    for (const g of step.geometry_refs) {
      const li = document.createElement("li");
      li.textContent = g;
      ul.appendChild(li);
    }
    card.appendChild(ul);
  }

  const footer = document.createElement("div");
  footer.className = "step-footer-row";

  const note = document.createElement("textarea");
  note.className = step.instructor_note ? "note-input has-text" : "note-input";
  note.placeholder = "Instructor note";
  note.value = step.instructor_note ?? "";
  note.addEventListener("input", () => {
    const v = note.value.trim();
    step.instructor_note = v ? note.value : null;
    note.classList.toggle("has-text", Boolean(v));
    state.manualEdits.notes.set(step.step_id, step.instructor_note);
    setDirty(true);
    scheduleExportRefresh();
  });

  const btnAttach = document.createElement("button");
  btnAttach.type = "button";
  btnAttach.className = "btn-xs";
  btnAttach.textContent = "Attach image";
  btnAttach.addEventListener("click", () => attachScreenshotToStep(step));

  if (state.templateSnippets.length) {
    const snipSel = document.createElement("select");
    snipSel.className = "btn-xs snippet-select";
    snipSel.ariaLabel = "Insert annotation snippet";
    const placeholder = document.createElement("option");
    placeholder.value = "";
    placeholder.textContent = "Insert snippet…";
    snipSel.appendChild(placeholder);
    state.templateSnippets.forEach((sn, idx) => {
      const opt = document.createElement("option");
      opt.value = String(idx);
      opt.textContent = sn.length > 36 ? `${sn.slice(0, 36)}…` : sn;
      snipSel.appendChild(opt);
    });
    snipSel.addEventListener("change", () => {
      if (snipSel.value === "") return;
      const text = state.templateSnippets[Number(snipSel.value)];
      if (!text) return;
      note.value = note.value.trim() ? `${note.value.trim()}\n${text}` : text;
      step.instructor_note = note.value;
      note.classList.add("has-text");
      state.manualEdits.notes.set(step.step_id, step.instructor_note);
      snipSel.value = "";
      setDirty(true);
      scheduleExportRefresh();
    });
    footer.append(note, snipSel, btnAttach);
  } else {
    footer.append(note, btnAttach);
  }
  card.appendChild(footer);

  const attachments = step.attachments || [];
  if (attachments.length) {
    const list = document.createElement("div");
    list.className = "attachments-grid";
    attachments.forEach((att, idx) => {
      const row = document.createElement("div");
      row.className = "att-card";

      const img = document.createElement("img");
      img.src = att.data_url;
      img.alt = att.caption || att.file_name;

      const cap = document.createElement("input");
      cap.type = "text";
      cap.className = "att-caption-input";
      cap.placeholder = att.file_name;
      cap.value = att.caption ?? "";
      cap.addEventListener("input", () => {
        att.caption = cap.value.trim() ? cap.value : null;
        state.manualEdits.attachments.set(step.step_id, [...step.attachments]);
        setDirty(true);
        scheduleExportRefresh();
      });

      const btnDel = document.createElement("button");
      btnDel.type = "button";
      btnDel.className = "btn-xs";
      btnDel.textContent = "Remove";
      btnDel.addEventListener("click", () => {
        step.attachments.splice(idx, 1);
        state.manualEdits.attachments.set(step.step_id, [...step.attachments]);
        setDirty(true);
        renderEditor();
        scheduleExportRefresh();
      });

      row.append(img, cap, btnDel);
      list.appendChild(row);
    });
    card.appendChild(list);
  }

  return card;
}

async function attachScreenshotToStep(step) {
  try {
    const att = await invoke("attach_screenshot_cmd", { caption: null });
    if (!att) return;
    if (!Array.isArray(step.attachments)) step.attachments = [];
    step.attachments.push(att);
    state.manualEdits.attachments.set(step.step_id, [...step.attachments]);
    setDirty(true);
    renderEditor();
    scheduleExportRefresh();
    setStatus(`Attached ${att.file_name} to ${step.step_id}`, "ok");
  } catch (err) {
    setStatus(`Attach image failed: ${err}`, "error");
  }
}

function moveStep(stepId, delta) {
  const ordered = [...state.payload.lesson.steps].sort((a, b) => a.display_order - b.display_order);
  const idx = ordered.findIndex((s) => s.step_id === stepId);
  const target = idx + delta;
  if (idx < 0 || target < 0 || target >= ordered.length) return;
  [ordered[idx], ordered[target]] = [ordered[target], ordered[idx]];
  ordered.forEach((s, i) => {
    s.display_order = i;
    state.manualEdits.displayOrder.set(s.step_id, i);
  });
  setDirty(true);
  renderEditor();
  highlightSelectedStep();
  scheduleExportRefresh();
}

function renderSvg() {
  const { scene, scene_svg } = state.payload;
  el.svgStage.innerHTML = "";
  state.svgViewBox = null;
  if (!scene_svg) {
    el.svgInfo.textContent = "No DXF attached";
    el.svgStage.innerHTML = '<div class="muted center-msg">Attach an ASCII .DXF file to preview verified geometry</div>';
    return;
  }
  el.svgInfo.textContent = `${scene.entities.length} entities · ${scene.layers.length} layers`;
  const wrap = document.createElement("div");
  wrap.className = "svg-zoom-wrap";
  wrap.innerHTML = scene_svg;

  const svgEl = wrap.querySelector("svg");
  if (svgEl) {
    const vbAttr = svgEl.getAttribute("viewBox");
    if (vbAttr) {
      const parts = vbAttr.trim().split(/\s+/).map(Number);
      if (parts.length === 4 && parts.every(Number.isFinite)) {
        state.svgViewBox = {
          x: parts[0], y: parts[1], w: parts[2], h: parts[3],
          baseX: parts[0], baseY: parts[1], baseW: parts[2], baseH: parts[3],
        };
      }
    }
    wireSvgPanZoom(svgEl);
  }

  wrap.querySelectorAll(".cad-entity").forEach((node) => {
    node.addEventListener("mouseenter", () => {
      const t = node.getAttribute("data-entity-type") || "";
      const h = node.getAttribute("data-handle") || "none";
      const l = node.getAttribute("data-layer") || "";
      el.svgHover.textContent = `${t} · handle ${h} · layer ${l}`;
    });
    node.addEventListener("click", (ev) => {
      ev.stopPropagation();
      const handle = node.getAttribute("data-handle");
      if (!handle) return;
      const owning = findStepsForHandle(handle);
      if (!owning.length) {
        el.svgHover.textContent = `Handle ${handle} has no matched logged step (possible GUI/modify/pre-existing geometry)`;
        return;
      }
      // Cycle if multiple steps reference the same handle.
      const curPos = owning.indexOf(state.selectedStepId);
      const nextStepId = owning[(curPos + 1) % owning.length];
      state.selectedStepId = nextStepId;
      state.timelineActive = false;
      syncTimelineToSelection();
      highlightSelectedStep();
      const card = el.stepsContainer.querySelector(`.step-card[data-step-id="${nextStepId}"]`);
      if (card) card.scrollIntoView({ block: "nearest", behavior: "auto" });
      if (owning.length > 1) {
        el.svgHover.textContent = `Handle ${handle} linked to ${owning.length} steps (${owning.join(", ")}) — clicked again to cycle`;
      }
    });
  });
  el.svgStage.appendChild(wrap);
}

function findStepsForHandle(handle) {
  const out = [];
  for (const [sid, list] of Object.entries(state.payload.step_handles || {})) {
    if (list.includes(handle)) out.push(sid);
  }
  for (const [sid, list] of Object.entries(state.payload.candidate_handles || {})) {
    if (list.includes(handle) && !out.includes(sid)) out.push(sid);
  }
  return out;
}

function updateSvgViewBox() {
  const svgEl = el.svgStage.querySelector("svg");
  const vb = state.svgViewBox;
  if (!svgEl || !vb) return;
  svgEl.setAttribute("viewBox", `${vb.x.toFixed(2)} ${vb.y.toFixed(2)} ${vb.w.toFixed(2)} ${vb.h.toFixed(2)}`);
}

function zoomSvgAround(factor, clientX = null, clientY = null) {
  const svgEl = el.svgStage.querySelector("svg");
  const vb = state.svgViewBox;
  if (!svgEl || !vb) return;
  const nextW = Math.min(vb.baseW * 3, Math.max(vb.baseW * 0.1, vb.w * factor));
  const nextH = (nextW / vb.baseW) * vb.baseH;
  const rect = svgEl.getBoundingClientRect();
  const rx = clientX !== null && rect.width > 0 ? (clientX - rect.left) / rect.width : 0.5;
  const ry = clientY !== null && rect.height > 0 ? (clientY - rect.top) / rect.height : 0.5;
  vb.x += (vb.w - nextW) * rx;
  vb.y += (vb.h - nextH) * ry;
  vb.w = nextW;
  vb.h = nextH;
  updateSvgViewBox();
}

function fitSvgAll() {
  const vb = state.svgViewBox;
  if (!vb) return;
  vb.x = vb.baseX;
  vb.y = vb.baseY;
  vb.w = vb.baseW;
  vb.h = vb.baseH;
  updateSvgViewBox();
}

function fitSvgSelected() {
  const svgEl = el.svgStage.querySelector("svg");
  const vb = state.svgViewBox;
  if (!svgEl || !vb) return;
  const nodes = Array.from(svgEl.querySelectorAll(".cad-entity.is-highlighted, .cad-entity.is-ambiguous"));
  if (!nodes.length) {
    fitSvgAll();
    return;
  }
  let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
  for (const n of nodes) {
    try {
      const b = n.getBBox();
      if (b.width === 0 && b.height === 0) continue;
      minX = Math.min(minX, b.x);
      minY = Math.min(minY, b.y);
      maxX = Math.max(maxX, b.x + b.width);
      maxY = Math.max(maxY, b.y + b.height);
    } catch {
      // Ignore unmeasurable SVG nodes.
    }
  }
  if (!Number.isFinite(minX)) {
    fitSvgAll();
    return;
  }
  const pad = Math.max(maxX - minX, maxY - minY, 20) * 0.25;
  const targetW = Math.max(maxX - minX + pad * 2, vb.baseW * 0.12);
  const targetH = (targetW / vb.baseW) * vb.baseH;
  const cx = (minX + maxX) * 0.5;
  const cy = (minY + maxY) * 0.5;
  vb.x = cx - targetW * 0.5;
  vb.y = cy - targetH * 0.5;
  vb.w = targetW;
  vb.h = targetH;
  updateSvgViewBox();
}

function wireSvgPanZoom(svgEl) {
  let panning = false;
  let lastX = 0;
  let lastY = 0;

  svgEl.addEventListener("wheel", (e) => {
    e.preventDefault();
    zoomSvgAround(e.deltaY < 0 ? 0.85 : 1.18, e.clientX, e.clientY);
  }, { passive: false });

  svgEl.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    panning = true;
    lastX = e.clientX;
    lastY = e.clientY;
    el.svgStage.classList.add("is-panning");
    svgEl.setPointerCapture(e.pointerId);
  });
  svgEl.addEventListener("pointermove", (e) => {
    if (!panning || !state.svgViewBox) return;
    const rect = svgEl.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    const dx = ((e.clientX - lastX) / rect.width) * state.svgViewBox.w;
    const dy = ((e.clientY - lastY) / rect.height) * state.svgViewBox.h;
    state.svgViewBox.x -= dx;
    state.svgViewBox.y -= dy;
    lastX = e.clientX;
    lastY = e.clientY;
    updateSvgViewBox();
  });
  const endPan = () => {
    panning = false;
    el.svgStage.classList.remove("is-panning");
  };
  svgEl.addEventListener("pointerup", endPan);
  svgEl.addEventListener("pointercancel", endPan);
}

function renderRawLog() {
  const lines = state.payload.raw_lines;
  el.logInfo.textContent = lines.length ? `${lines.length} raw lines` : "No raw log loaded";
  el.rawLogViewer.innerHTML = "";
  if (!lines.length) {
    el.rawLogViewer.innerHTML = '<div class="muted center-msg">Open the original .LOG to inspect raw lines</div>';
    return;
  }
  const frag = document.createDocumentFragment();
  for (const line of lines) {
    const row = document.createElement("div");
    row.className = "log-row";
    row.dataset.lineStart = String(line.line_start);
    row.dataset.lineEnd = String(line.line_end);

    const ln = document.createElement("span");
    ln.className = "log-ln";
    ln.textContent = String(line.line_start);

    const kind = document.createElement("span");
    kind.className = "log-kind";
    kind.textContent = line.kind;

    const txt = document.createElement("span");
    txt.textContent = line.raw_text;

    row.append(ln, kind, txt);
    frag.appendChild(row);
  }
  el.rawLogViewer.appendChild(frag);
}

function applySearchFilter() {
  if (!state.payload) return;
  const q = state.searchQuery.trim().toLowerCase();
  let logHits = 0;
  el.rawLogViewer.querySelectorAll(".log-row").forEach((row) => {
    const text = row.textContent.toLowerCase();
    const hit = Boolean(q && text.includes(q));
    row.classList.toggle("search-hit", hit);
    if (hit) logHits += 1;
  });
  el.logMatchInfo.textContent = q ? `${logHits} log hit${logHits === 1 ? "" : "s"}` : "";
}

function highlightSelectedStep() {
  if (!state.payload) return;
  const step = state.payload.lesson.steps.find((s) => s.step_id === state.selectedStepId);

  el.stepsContainer.querySelectorAll(".step-card").forEach((c) => {
    c.classList.toggle("selected", c.dataset.stepId === state.selectedStepId);
  });

  const handles = new Set(state.payload.step_handles[state.selectedStepId] || []);
  const candHandles = new Set(state.payload.candidate_handles?.[state.selectedStepId] || []);
  const tlSteps = getTimelineSteps();
  const revealedHandles = new Set();
  const useCumulative = state.timelineActive && state.timelineIndex >= 0 && tlSteps.length > 0;
  if (useCumulative) {
    for (let i = 0; i <= Math.min(state.timelineIndex, tlSteps.length - 1); i += 1) {
      const sid = tlSteps[i].step_id;
      for (const h of (state.payload.step_handles[sid] || [])) revealedHandles.add(h);
    }
  }
  el.svgStage.querySelectorAll(".cad-entity").forEach((node) => {
    const h = node.getAttribute("data-handle");
    const isHit = Boolean(h && handles.has(h));
    const isCand = Boolean(h && candHandles.has(h));
    node.classList.toggle("is-highlighted", isHit);
    node.classList.toggle("is-ambiguous", isCand);
    node.classList.toggle("is-dimmed", useCumulative && !isHit && !isCand && (!h || !revealedHandles.has(h)));
  });
  if (step) {
    if (handles.size) {
      el.svgHover.textContent = `${step.step_id} (${step.command}) · handles ${Array.from(handles).join(", ")}`;
    } else if (candHandles.size) {
      el.svgHover.textContent = `${step.step_id} (${step.command}) · ambiguous candidates ${Array.from(candHandles).join(", ")}`;
    } else {
      el.svgHover.textContent = `${step.step_id} (${step.command}) · no matched DXF handle (${step.match_status || "unverified"})`;
    }
  }

  let firstMatch = null;
  el.rawLogViewer.querySelectorAll(".log-row").forEach((row) => {
    const ls = Number(row.dataset.lineStart);
    const le = Number(row.dataset.lineEnd);
    const hit = Boolean(step && le >= step.line_start && ls <= step.line_end);
    row.classList.toggle("in-range", hit);
    if (hit && !firstMatch) firstMatch = row;
  });
  if (firstMatch) {
    firstMatch.scrollIntoView({ block: "center", behavior: "auto" });
  }
  try {
    const prevEl = el.htmlPreviewFrame.contentDocument?.getElementById(`preview-step-${state.selectedStepId}`);
    if (prevEl) prevEl.scrollIntoView({ block: "center", behavior: "auto" });
  } catch {
    // Sandboxed iframe may block contentDocument access; safe to skip.
  }
  renderComparePanel();
}

const MODIFY_CMDS = new Set(["OFFSET", "TRIM", "EXTEND", "FILLET", "CHAMFER", "COPY", "MOVE", "MIRROR", "ROTATE", "ERASE"]);

function getTimelineSteps() {
  if (!state.payload) return [];
  return [...state.payload.lesson.steps]
    .filter((s) => state.timelineIncludeFiltered || (s.visible && s.lifecycle === "active"))
    .sort((a, b) => a.display_order - b.display_order);
}

function renderTimeline() {
  const steps = getTimelineSteps();
  el.tlScrubber.max = String(Math.max(0, steps.length - 1));
  if (state.timelineIndex >= steps.length) state.timelineIndex = steps.length - 1;
  if (state.timelineIndex < 0 && steps.length) {
    const selIdx = steps.findIndex((s) => s.step_id === state.selectedStepId);
    state.timelineIndex = selIdx >= 0 ? selIdx : 0;
  }
  el.tlScrubber.value = String(Math.max(0, state.timelineIndex));
  el.tlStatus.textContent = steps.length ? `${state.timelineIndex + 1} / ${steps.length}` : "0 / 0";
  const cur = steps[state.timelineIndex];
  if (cur && MODIFY_CMDS.has(cur.command)) {
    el.tlNote.textContent = `${cur.command}: intermediate pre-final geometry unavailable from final DXF alone.`;
  } else if (cur?.match_status === "ambiguous") {
    el.tlNote.textContent = `${cur.command}: multiple indistinguishable DXF candidates.`;
  } else {
    el.tlNote.textContent = cur ? `${cur.command} (${cur.match_status || cur.epistemic})` : "";
  }
}

function setTimelineStep(idx) {
  const steps = getTimelineSteps();
  if (!steps.length) return;
  state.timelineActive = true;
  state.timelineIndex = Math.min(steps.length - 1, Math.max(0, idx));
  const cur = steps[state.timelineIndex];
  state.selectedStepId = cur.step_id;
  renderTimeline();
  highlightSelectedStep();
  const card = el.stepsContainer.querySelector(`.step-card[data-step-id="${cur.step_id}"]`);
  if (card) card.scrollIntoView({ block: "nearest", behavior: "auto" });
}

function stopPlayback() {
  state.playing = false;
  clearInterval(state.playTimer);
  state.playTimer = null;
  el.btnTlPlay.textContent = "Play";
}

function togglePlay() {
  if (state.playing) {
    stopPlayback();
    return;
  }
  const steps = getTimelineSteps();
  if (!steps.length) return;
  state.playing = true;
  el.btnTlPlay.textContent = "Pause";
  const intervalMs = Math.max(250, Math.round(900 / state.playSpeed));
  state.playTimer = setInterval(() => {
    const list = getTimelineSteps();
    if (!list.length || state.timelineIndex >= list.length - 1) {
      stopPlayback();
      return;
    }
    setTimelineStep(state.timelineIndex + 1);
  }, intervalMs);
}

function renderComparePanel() {
  const panel = el.comparePanel;
  panel.innerHTML = "";
  const step = state.payload?.lesson?.steps.find((s) => s.step_id === state.selectedStepId);
  const showForModify = Boolean(step && MODIFY_CMDS.has(step.command));
  if (!showForModify && !state.checkpointDiff) {
    panel.classList.add("hidden");
    return;
  }
  panel.classList.remove("hidden");

  if (state.checkpointDiff) {
    const d = state.checkpointDiff;
    const summary = document.createElement("div");
    summary.textContent = `Checkpoint DXF Diff — Added: ${d.added.length} · Removed: ${d.removed.length} · Modified: ${d.modified.length} · Unchanged: ${d.unchanged_count}`;
    const btnClear = document.createElement("button");
    btnClear.type = "button";
    btnClear.className = "btn-xs";
    btnClear.textContent = "Clear diff";
    btnClear.style.marginLeft = "8px";
    btnClear.addEventListener("click", () => {
      state.checkpointDiff = null;
      renderComparePanel();
    });
    panel.append(summary, btnClear);
    return;
  }

  const head = document.createElement("div");
  head.textContent = `Before/After (${step.command}): ${step.match_explanation || "Selection handles absent from LOGFILEON."}`;
  const btnPick = document.createElement("button");
  btnPick.type = "button";
  btnPick.className = "btn-xs";
  btnPick.style.marginTop = "4px";
  btnPick.textContent = "Diff before.dxf vs after.dxf";
  btnPick.addEventListener("click", runCheckpointDiff);
  panel.append(head, btnPick);
}

async function runCheckpointDiff() {
  try {
    const beforePath = await invoke("pick_file_cmd", { kind: "dxf" });
    if (!beforePath) return;
    const afterPath = await invoke("pick_file_cmd", { kind: "dxf" });
    if (!afterPath) return;
    const diff = await invoke("diff_dxf_pair_cmd", { beforePath, afterPath });
    state.checkpointDiff = diff;
    renderComparePanel();
    setStatus(`Checkpoint diff ready: +${diff.added.length} / -${diff.removed.length} / ~${diff.modified.length}`, "ok");
  } catch (err) {
    setStatus(`DXF diff failed: ${err}`, "error");
  }
}

async function applyTemplateFile() {
  if (!state.payload) return;
  try {
    const path = await invoke("pick_file_cmd", { kind: "template_json" });
    if (!path) return;
    const tpl = await invoke("open_template_json_cmd", { path });
    const lesson = state.payload.lesson;
    if (tpl.default_subtitle && !lesson.subtitle) {
      lesson.subtitle = tpl.default_subtitle;
      state.manualEdits.subtitle = tpl.default_subtitle;
    }
    for (const sec of lesson.sections) {
      const override = tpl.section_title_overrides?.[sec.section_id];
      if (override) {
        sec.title = override;
        state.manualEdits.sectionTitles.set(sec.section_id, override);
      }
    }
    state.templateSnippets = Array.isArray(tpl.annotation_snippets) ? tpl.annotation_snippets : [];
    state.showEpistemicBadges = Boolean(tpl.default_show_badges ?? true);
    state.includeAppendix = Boolean(tpl.default_include_appendix ?? true);
    el.chkBadges.checked = state.showEpistemicBadges;
    el.chkAppendix.checked = state.includeAppendix;
    setDirty(true);
    renderEditor();
    scheduleExportRefresh();
    setStatus(`Applied template "${tpl.name}" (${state.templateSnippets.length} snippet(s))`, "ok");
  } catch (err) {
    setStatus(`Apply template failed: ${err}`, "error");
  }
}

async function saveTemplateFile() {
  if (!state.payload) return;
  const lesson = state.payload.lesson;
  const overrides = {};
  for (const sec of lesson.sections) {
    overrides[sec.section_id] = sec.title;
  }
  const tpl = {
    schema: "cadl.docgen.template",
    schema_version: "1.0.0",
    name: lesson.title || "CADLearn Template",
    default_subtitle: lesson.subtitle || null,
    section_title_overrides: overrides,
    annotation_snippets: state.templateSnippets,
    default_show_badges: state.showEpistemicBadges,
    default_include_appendix: state.includeAppendix,
  };
  try {
    const saved = await invoke("save_template_cmd", {
      template: tpl,
      suggestedName: "cadlearn-lesson",
    });
    if (saved) setStatus(`Saved reusable template ${saved}`, "ok");
  } catch (err) {
    setStatus(`Save template failed: ${err}`, "error");
  }
}

async function runExportDialog(format) {
  if (!state.payload) return;
  const slug = (state.payload.lesson.title || "cadl-lesson")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "") || "cadl-lesson";
  try {
    const savedPath = await invoke("export_with_dialog_cmd", {
      request: {
        format,
        suggested_name: slug,
        render: buildRenderRequest(),
      },
    });
    if (savedPath) {
      if (format === "lesson_json") {
        setDirty(false);
        if (state.prefs) state.prefs.last_lesson_path = savedPath;
        persistPrefs();
      }
      setStatus(`Saved ${savedPath}`, "ok");
    }
  } catch (err) {
    setStatus(`Export failed: ${err}`, "error");
  }
}

async function triggerPrintPdf() {
  if (!state.payload) return;
  await refreshExports();
  if (!state.lastExports?.html) return;
  const parser = new DOMParser();
  const doc = parser.parseFromString(state.lastExports.html, "text/html");
  const rawCss = doc.querySelector("style")?.textContent || "";
  const mainHtml = doc.querySelector("main")?.outerHTML || "";

  // Scope embedded print CSS strictly inside .print-sheet to prevent leaking into the live studio DOM.
  const scopedCss = rawCss
    .replace(/:root\s*\{[^}]*\}/g, "")
    .replace(/@media\s+print\s*\{[\s\S]*\}/g, "")
    .replace(/(^|\})\s*([^{}]+)\{/g, (_, brace, sel) => {
      const s = sel.trim();
      if (!s || s.startsWith("@")) return `${brace} ${s} {`;
      const prefixed = s
        .split(",")
        .map((part) => {
          const p = part.trim();
          return p === "body" || p === "*" ? `.print-sheet ${p === "body" ? ".doc" : "*"}` : `.print-sheet ${p}`;
        })
        .join(", ");
      return `${brace}\n${prefixed} {`;
    });

  el.printSheet.innerHTML = "";
  const styleEl = document.createElement("style");
  styleEl.textContent = `@media print { ${scopedCss} }`;
  el.printSheet.appendChild(styleEl);
  const wrap = document.createElement("div");
  wrap.innerHTML = mainHtml;
  el.printSheet.appendChild(wrap);
  const cleanup = () => {
    el.printSheet.innerHTML = "";
  };
  window.addEventListener("afterprint", cleanup, { once: true });
  window.print();
}

async function handlePickFile(kind) {
  try {
    const path = await invoke("pick_file_cmd", { kind });
    if (!path) return;
    if (kind === "dxf") {
      if (!state.payload?.log_path) {
        setStatus("Open a .LOG file before attaching a .DXF drawing", "error");
        return;
      }
      await loadSession(state.payload.log_path, path, true);
    } else if (kind === "lesson_json") {
      await openLessonJson(path);
    } else {
      await loadSession(path, state.payload?.dxf_path || null, false);
    }
  } catch (err) {
    setStatus(`File picker error: ${err}`, "error");
  }
}

function wireSplitter(handle, side) {
  let active = false;
  let startX = 0;
  let startW = 0;

  const getCurrent = () => {
    const val = getComputedStyle(document.documentElement).getPropertyValue(
      side === "left" ? "--pane-left-w" : "--pane-right-w"
    );
    return parseInt(val, 10) || (side === "left" ? 272 : 440);
  };

  handle.addEventListener("pointerdown", (e) => {
    active = true;
    startX = e.clientX;
    startW = getCurrent();
    handle.classList.add("dragging");
    handle.setPointerCapture(e.pointerId);
  });

  handle.addEventListener("pointermove", (e) => {
    if (!active) return;
    const dx = e.clientX - startX;
    const next = side === "left" ? startW + dx : startW - dx;
    const leftW = side === "left" ? next : (state.prefs?.pane_left_w ?? 272);
    const rightW = side === "right" ? next : (state.prefs?.pane_right_w ?? 440);
    applyPaneWidths(leftW, rightW);
  });

  const finish = () => {
    if (!active) return;
    active = false;
    handle.classList.remove("dragging");
    persistPrefs();
  };
  handle.addEventListener("pointerup", finish);
  handle.addEventListener("pointercancel", finish);

  handle.addEventListener("keydown", (e) => {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    e.preventDefault();
    const step = e.key === "ArrowRight" ? 16 : -16;
    const cur = getCurrent();
    const next = side === "left" ? cur + step : cur - step;
    applyPaneWidths(
      side === "left" ? next : (state.prefs?.pane_left_w ?? 272),
      side === "right" ? next : (state.prefs?.pane_right_w ?? 440)
    );
    persistPrefs();
  });
}

function wireEvents() {
  document.getElementById("btn-open-log").addEventListener("click", () => handlePickFile("log"));
  document.getElementById("btn-empty-log").addEventListener("click", () => handlePickFile("log"));
  document.getElementById("btn-open-dxf").addEventListener("click", () => handlePickFile("dxf"));
  document.getElementById("btn-open-json").addEventListener("click", () => handlePickFile("lesson_json"));
  document.getElementById("btn-empty-json").addEventListener("click", () => handlePickFile("lesson_json"));
  document.getElementById("btn-load-sample").addEventListener("click", loadSampleSession);
  document.getElementById("btn-empty-sample").addEventListener("click", loadSampleSession);
  el.btnRestoreRecent.addEventListener("click", () => {
    if (state.prefs?.last_log_path) {
      loadSession(state.prefs.last_log_path, state.prefs.last_dxf_path || null, false);
    }
  });

  el.btnExportMd.addEventListener("click", () => runExportDialog("markdown"));
  el.btnExportHtml.addEventListener("click", () => runExportDialog("html"));
  el.btnExportJson.addEventListener("click", () => runExportDialog("lesson_json"));
  el.btnPrintPdf.addEventListener("click", triggerPrintPdf);

  el.chkDefaultFilter.addEventListener("change", () => {
    state.useDefaultFilter = el.chkDefaultFilter.checked;
    persistPrefs();
    if (state.payload?.log_path) loadSession(state.payload.log_path, state.payload.dxf_path, true);
  });
  el.chkWin1252.addEventListener("change", () => {
    state.allowWin1252 = el.chkWin1252.checked;
    if (state.payload?.log_path) loadSession(state.payload.log_path, state.payload.dxf_path, true);
  });
  el.chkShowHidden.addEventListener("change", () => {
    state.showHiddenInEditor = el.chkShowHidden.checked;
    if (state.payload) renderEditor();
  });
  el.chkBadges.addEventListener("change", () => {
    state.showEpistemicBadges = el.chkBadges.checked;
    persistPrefs();
    scheduleExportRefresh();
  });
  el.chkAppendix.addEventListener("change", () => {
    state.includeAppendix = el.chkAppendix.checked;
    persistPrefs();
    scheduleExportRefresh();
  });

  el.inpTitle.addEventListener("input", () => {
    if (!state.payload) return;
    state.payload.lesson.title = el.inpTitle.value;
    state.manualEdits.title = el.inpTitle.value;
    setDirty(true);
    scheduleExportRefresh();
  });
  el.inpSubtitle.addEventListener("input", () => {
    if (!state.payload) return;
    const v = el.inpSubtitle.value.trim();
    const val = v ? el.inpSubtitle.value : null;
    state.payload.lesson.subtitle = val;
    state.manualEdits.subtitle = val;
    setDirty(true);
    scheduleExportRefresh();
  });

  el.inpSearch.addEventListener("input", () => {
    state.searchQuery = el.inpSearch.value;
    renderEditor();
    highlightSelectedStep();
    applySearchFilter();
  });

  // Right pane tabs
  document.querySelectorAll(".tab").forEach((tab) => {
    tab.addEventListener("click", () => {
      const target = tab.dataset.tab;
      document.querySelectorAll(".tab").forEach((t) => {
        const active = t === tab;
        t.classList.toggle("active", active);
        t.setAttribute("aria-selected", String(active));
      });
      document.querySelectorAll(".tab-panel").forEach((p) => {
        p.classList.toggle("active", p.id === `tab-${target}`);
      });
    });
  });

  // Preview format toggle
  const btnPrevHtml = document.getElementById("btn-prev-html");
  const btnPrevMd = document.getElementById("btn-prev-md");
  btnPrevHtml.addEventListener("click", () => {
    state.previewMode = "html";
    btnPrevHtml.classList.add("active");
    btnPrevMd.classList.remove("active");
    el.htmlPreviewFrame.classList.remove("hidden");
    el.mdPreviewPre.classList.add("hidden");
  });
  btnPrevMd.addEventListener("click", () => {
    state.previewMode = "md";
    btnPrevMd.classList.add("active");
    btnPrevHtml.classList.remove("active");
    el.mdPreviewPre.classList.remove("hidden");
    el.htmlPreviewFrame.classList.add("hidden");
  });

  // SVG zoom controls (native viewBox pan/zoom/fit)
  document.getElementById("btn-zoom-in").addEventListener("click", () => zoomSvgAround(0.8));
  document.getElementById("btn-zoom-out").addEventListener("click", () => zoomSvgAround(1.25));
  document.getElementById("btn-zoom-fit").addEventListener("click", fitSvgAll);
  el.btnZoomSel.addEventListener("click", fitSvgSelected);
  el.btnCompareDxf.addEventListener("click", runCheckpointDiff);

  // Panel collapse controls
  el.btnToggleLeft.addEventListener("click", () => {
    state.leftCollapsed = !state.leftCollapsed;
    applyPaneLayout();
    persistPrefs();
  });
  el.btnToggleRight.addEventListener("click", () => {
    state.rightCollapsed = !state.rightCollapsed;
    applyPaneLayout();
    persistPrefs();
  });

  // Templates
  el.btnApplyTemplate.addEventListener("click", applyTemplateFile);
  el.btnSaveTemplate.addEventListener("click", saveTemplateFile);

  // Timeline playback controls
  el.btnTlPrev.addEventListener("click", () => { stopPlayback(); setTimelineStep(state.timelineIndex - 1); });
  el.btnTlNext.addEventListener("click", () => { stopPlayback(); setTimelineStep(state.timelineIndex + 1); });
  el.btnTlPlay.addEventListener("click", togglePlay);
  el.selTlSpeed.addEventListener("change", () => {
    state.playSpeed = Number(el.selTlSpeed.value) || 1;
    if (state.playing) { stopPlayback(); togglePlay(); }
  });
  el.tlScrubber.addEventListener("input", () => {
    stopPlayback();
    setTimelineStep(Number(el.tlScrubber.value) || 0);
  });
  el.chkTlFiltered.addEventListener("change", () => {
    stopPlayback();
    state.timelineIncludeFiltered = el.chkTlFiltered.checked;
    state.timelineIndex = 0;
    renderTimeline();
    highlightSelectedStep();
  });

  // Resizable splitters
  wireSplitter(el.splitterLeft, "left");
  wireSplitter(el.splitterRight, "right");

  // Keyboard shortcuts
  window.addEventListener("keydown", (e) => {
    const typing = Boolean(e.target.closest("input, textarea, select"));
    if (e.ctrlKey || e.metaKey) {
      const k = e.key.toLowerCase();
      if (k === "[") {
        e.preventDefault();
        state.leftCollapsed = !state.leftCollapsed;
        applyPaneLayout();
        persistPrefs();
      } else if (k === "]") {
        e.preventDefault();
        state.rightCollapsed = !state.rightCollapsed;
        applyPaneLayout();
        persistPrefs();
      } else if (k === "o") {
        e.preventDefault();
        handlePickFile("log");
      } else if (k === "s" && state.payload) {
        e.preventDefault();
        runExportDialog("lesson_json");
      } else if (k === "p" && state.payload) {
        e.preventDefault();
        triggerPrintPdf();
      } else if (k === "f" && state.payload) {
        e.preventDefault();
        el.inpSearch.focus();
        el.inpSearch.select();
      }
      return;
    }
    if (!typing && state.payload && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      const cards = Array.from(el.stepsContainer.querySelectorAll(".step-card"));
      if (!cards.length) return;
      const curIdx = cards.findIndex((c) => c.dataset.stepId === state.selectedStepId);
      const nextIdx = e.key === "ArrowDown"
        ? Math.min(cards.length - 1, curIdx + 1)
        : Math.max(0, curIdx - 1);
      if (nextIdx >= 0 && cards[nextIdx]) {
        e.preventDefault();
        state.selectedStepId = cards[nextIdx].dataset.stepId;
        state.timelineActive = false;
        syncTimelineToSelection();
        highlightSelectedStep();
        cards[nextIdx].scrollIntoView({ block: "nearest" });
      }
    }
  });

  // Unsaved-changes guard on OS window close
  if (tauriWindow?.getCurrentWindow) {
    const win = tauriWindow.getCurrentWindow();
    win.onCloseRequested(async (event) => {
      if (!state.dirty) return;
      event.preventDefault();
      const ok = await confirmDiscardIfDirty("closing CADLearn");
      if (ok) {
        setDirty(false);
        await win.close();
      }
    }).catch(() => {});
  }

  // Native Tauri drag-and-drop (.LOG, .DXF, .JSON)
  if (tauriEvent?.listen) {
    tauriEvent.listen("tauri://drag-enter", () => el.dropzone.classList.add("drag-over"));
    tauriEvent.listen("tauri://drag-leave", () => el.dropzone.classList.remove("drag-over"));
    tauriEvent.listen("tauri://drag-drop", (event) => {
      el.dropzone.classList.remove("drag-over");
      const paths = event.payload?.paths || [];
      let droppedLog = null;
      let droppedDxf = null;
      let droppedJson = null;
      for (const p of paths) {
        const lower = String(p).toLowerCase();
        if (lower.endsWith(".log") || lower.endsWith(".txt")) droppedLog = p;
        else if (lower.endsWith(".dxf")) droppedDxf = p;
        else if (lower.endsWith(".json")) droppedJson = p;
      }
      if (droppedJson && !droppedLog) {
        openLessonJson(droppedJson);
        return;
      }
      const nextLog = droppedLog || state.payload?.log_path;
      const nextDxf = droppedDxf || (droppedLog ? null : state.payload?.dxf_path);
      if (nextLog) {
        loadSession(nextLog, nextDxf, !droppedLog);
      } else {
        setStatus("Drop an AutoCAD .LOG (with optional .DXF) or a saved .JSON lesson", "error");
      }
    });
  }
}

wireEvents();
initPrefs();

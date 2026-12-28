// CADLearn Workbench — zero-build vanilla ES module controller.
// Communicates solely with in-process Rust Tauri 2 commands in `crates/cadl-*`.

const tauriCore = window.__TAURI__?.core;
const tauriEvent = window.__TAURI__?.event;
const tauriWindow = window.__TAURI__?.window;

const MODE_LABELS = {
  plan: "Plan and teach",
  log: "Log lesson",
  kb: "Knowledge base",
  trace: "Live trace",
  bridge: "Host bridge",
};

const MODIFY_CMDS = new Set([
  "OFFSET", "TRIM", "EXTEND", "FILLET", "CHAMFER", "COPY", "MOVE", "MIRROR", "ROTATE", "ERASE",
]);

const state = {
  mode: "plan",
  // Plan & teach state
  planPayload: null,
  planSelectedId: null,
  planSelectedStepId: null,
  planDirty: false,
  // Log lesson state
  payload: null,
  selectedStepId: null,
  dirty: false,
  useDefaultFilter: true,
  allowWin1252: false,
  excludeCommands: new Set(),
  includeCommands: new Set(),
  showHiddenInEditor: true,
  showEpistemicBadges: true,
  includeAppendix: true,
  templateSnippets: [],
  manualEdits: emptyManualEdits(),
  // Knowledge base state
  kb: null,
  kbPath: null,
  kbTab: "motifs",
  // Live trace state
  tracePayload: null,
  traceAtSeq: null,
  // Shared inspector & viewport state
  rightTab: "svg",
  analysisTab: "relations",
  svgViewBox: null,
  highlightedHandles: new Set(),
  ambiguousHandles: new Set(),
  defectHandles: new Set(),
  selectedAnalysisKey: null,
  checkpointDiff: null,
  // Playback timeline
  playing: false,
  playTimer: null,
  playSpeed: 1,
  timelineIndex: -1,
  timelineActive: false,
  timelineIncludeFiltered: false,
  // Layout & prefs
  leftCollapsed: false,
  rightCollapsed: false,
  searchQuery: "",
  lastExports: null,
  previewTimer: null,
  prefs: null,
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
  activeModeLabel: document.getElementById("active-mode-label"),
  topbarModeActions: document.getElementById("topbar-mode-actions"),
  dirtyIndicator: document.getElementById("dirty-indicator"),
  statusBar: document.getElementById("status-bar"),
  btnToggleLeft: document.getElementById("btn-toggle-left"),
  btnToggleRight: document.getElementById("btn-toggle-right"),
  btnExportJson: document.getElementById("btn-export-json"),
  btnExportMd: document.getElementById("btn-export-md"),
  btnExportHtml: document.getElementById("btn-export-html"),
  btnPrintPdf: document.getElementById("btn-print-pdf"),
  splitterLeft: document.getElementById("splitter-left"),
  splitterRight: document.getElementById("splitter-right"),
  // Plan elements
  dropzonePlan: document.getElementById("dropzone-plan"),
  planMetaDxf: document.getElementById("plan-meta-dxf"),
  planMetaKb: document.getElementById("plan-meta-kb"),
  planMetaUnits: document.getElementById("plan-meta-units"),
  planMetaEntities: document.getElementById("plan-meta-entities"),
  planMetaRelations: document.getElementById("plan-meta-relations"),
  planMetaDefects: document.getElementById("plan-meta-defects"),
  planSelectorList: document.getElementById("plan-selector-list"),
  chkPlanBadges: document.getElementById("chk-plan-badges"),
  chkPlanAppendix: document.getElementById("chk-plan-appendix"),
  planEmpty: document.getElementById("plan-empty"),
  planContent: document.getElementById("plan-content"),
  planDisclosureText: document.getElementById("plan-disclosure-text"),
  statPlanEntities: document.getElementById("stat-plan-entities"),
  statPlanUnits: document.getElementById("stat-plan-units"),
  statPlanRelations: document.getElementById("stat-plan-relations"),
  statPlanTol: document.getElementById("stat-plan-tol"),
  statPlanDefects: document.getElementById("stat-plan-defects"),
  statPlanDefectMeta: document.getElementById("stat-plan-defect-meta"),
  statPlanCount: document.getElementById("stat-plan-count"),
  statPlanKb: document.getElementById("stat-plan-kb"),
  planMatchBadge: document.getElementById("plan-match-badge"),
  planScoreBars: document.getElementById("plan-score-bars"),
  planAmbiguities: document.getElementById("plan-ambiguities"),
  inpPlanTitle: document.getElementById("inp-plan-title"),
  inpPlanSubtitle: document.getElementById("inp-plan-subtitle"),
  planStepsContainer: document.getElementById("plan-steps-container"),
  // Log elements
  dropzone: document.getElementById("dropzone"),
  metaLog: document.getElementById("meta-log"),
  metaDxf: document.getElementById("meta-dxf"),
  metaUnits: document.getElementById("meta-units"),
  metaCorr: document.getElementById("meta-corr"),
  metaVerified: document.getElementById("meta-verified"),
  metaUntested: document.getElementById("meta-untested"),
  btnApplyTemplate: document.getElementById("btn-apply-template"),
  btnSaveTemplate: document.getElementById("btn-save-template"),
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
  // KB elements
  kbMetaFile: document.getElementById("kb-meta-file"),
  kbMetaSchema: document.getElementById("kb-meta-schema"),
  kbMetaExercises: document.getElementById("kb-meta-exercises"),
  kbMetaMotifs: document.getElementById("kb-meta-motifs"),
  kbMetaPitfalls: document.getElementById("kb-meta-pitfalls"),
  kbMetaFeedback: document.getElementById("kb-meta-feedback"),
  kbEmpty: document.getElementById("kb-empty"),
  kbContent: document.getElementById("kb-content"),
  statKbExercises: document.getElementById("stat-kb-exercises"),
  statKbDags: document.getElementById("stat-kb-dags"),
  statKbMotifs: document.getElementById("stat-kb-motifs"),
  statKbRules: document.getElementById("stat-kb-rules"),
  statKbPitfalls: document.getElementById("stat-kb-pitfalls"),
  statKbThresholds: document.getElementById("stat-kb-thresholds"),
  kbPanelMotifs: document.getElementById("kb-panel-motifs"),
  kbPanelPitfalls: document.getElementById("kb-panel-pitfalls"),
  kbPanelGrammar: document.getElementById("kb-panel-grammar"),
  // Trace elements
  traceMetaFile: document.getElementById("trace-meta-file"),
  traceMetaSession: document.getElementById("trace-meta-session"),
  traceMetaRelease: document.getElementById("trace-meta-release"),
  traceMetaClr: document.getElementById("trace-meta-clr"),
  traceMetaStatus: document.getElementById("trace-meta-status"),
  traceMetaSha: document.getElementById("trace-meta-sha"),
  traceKeyframeList: document.getElementById("trace-keyframe-list"),
  traceEmpty: document.getElementById("trace-empty"),
  traceContent: document.getElementById("trace-content"),
  statTraceEvents: document.getElementById("stat-trace-events"),
  statTraceSeq: document.getElementById("stat-trace-seq"),
  statTraceCompleted: document.getElementById("stat-trace-completed"),
  statTraceCancelled: document.getElementById("stat-trace-cancelled"),
  statTraceEntities: document.getElementById("stat-trace-entities"),
  statTraceKeyframes: document.getElementById("stat-trace-keyframes"),
  statTraceWarnings: document.getElementById("stat-trace-warnings"),
  statTraceOpen: document.getElementById("stat-trace-open"),
  traceWarningsBox: document.getElementById("trace-warnings-box"),
  traceWarningsList: document.getElementById("trace-warnings-list"),
  traceTbody: document.getElementById("trace-tbody"),
  // Bridge elements
  inpBridgeAccore: document.getElementById("inp-bridge-accore"),
  inpBridgeDll: document.getElementById("inp-bridge-dll"),
  bridgeResult: document.getElementById("bridge-result"),
  mcpCmdText: document.getElementById("mcp-cmd-text"),
  // Right inspector
  svgInfo: document.getElementById("svg-info"),
  svgStage: document.getElementById("svg-stage"),
  svgHover: document.getElementById("svg-hover"),
  comparePanel: document.getElementById("compare-panel"),
  btnZoomSel: document.getElementById("btn-zoom-sel"),
  btnCompareDxf: document.getElementById("btn-compare-dxf"),
  btnAnaRelations: document.getElementById("btn-ana-relations"),
  btnAnaDefects: document.getElementById("btn-ana-defects"),
  analysisMeta: document.getElementById("analysis-meta"),
  analysisBody: document.getElementById("analysis-body"),
  logInfo: document.getElementById("log-info"),
  logMatchInfo: document.getElementById("log-match-info"),
  rawLogViewer: document.getElementById("raw-log-viewer"),
  htmlPreviewFrame: document.getElementById("html-preview-frame"),
  mdPreviewPre: document.getElementById("md-preview-pre"),
  // Timeline
  timelineBar: document.getElementById("timeline-bar"),
  btnTlPrev: document.getElementById("btn-tl-prev"),
  btnTlPlay: document.getElementById("btn-tl-play"),
  btnTlNext: document.getElementById("btn-tl-next"),
  selTlSpeed: document.getElementById("sel-tl-speed"),
  tlScrubber: document.getElementById("tl-scrubber"),
  tlToggleWrap: document.getElementById("tl-toggle-wrap"),
  chkTlFiltered: document.getElementById("chk-tl-filtered"),
  tlStatus: document.getElementById("tl-status"),
  tlNote: document.getElementById("tl-note"),
  toastRegion: document.getElementById("toast-region"),
};

function baseName(path) {
  if (!path) return "";
  return String(path).split(/[\\/]/).pop() || path;
}

function showToast(message, tone = "") {
  if (!el.toastRegion || !message) return;
  const maxToasts = 3;
  while (el.toastRegion.children.length >= maxToasts) {
    el.toastRegion.firstElementChild?.remove();
  }
  const toast = makeEl("div", tone ? `toast ${tone}` : "toast");
  toast.setAttribute("role", tone === "error" ? "alert" : "status");
  const msgEl = makeEl("span", "toast-msg", message);
  const closeBtn = makeEl("button", "toast-dismiss", "×");
  closeBtn.type = "button";
  closeBtn.setAttribute("aria-label", "Dismiss notification");
  toast.append(msgEl, closeBtn);
  el.toastRegion.appendChild(toast);

  let timer = null;
  let closed = false;
  const dismiss = () => {
    if (closed) return;
    closed = true;
    clearTimeout(timer);
    toast.classList.remove("is-open");
    toast.classList.add("is-closing");
    setTimeout(() => toast.remove(), 220);
  };
  const autoMs = tone === "error" ? 6000 : 3200;
  const arm = () => {
    clearTimeout(timer);
    timer = setTimeout(dismiss, autoMs);
  };
  toast.addEventListener("pointerenter", () => clearTimeout(timer));
  toast.addEventListener("pointerleave", arm);
  toast.addEventListener("click", dismiss);
  closeBtn.addEventListener("click", (e) => { e.stopPropagation(); dismiss(); });

  requestAnimationFrame(() => {
    toast.classList.add("is-open");
  });
  arm();
}

function setStatus(message, tone = "") {
  el.statusBar.textContent = message;
  el.statusBar.title = message;
  el.statusBar.className = tone ? `status-bar ${tone}` : "status-bar";
  if (tone === "ok" || tone === "error") {
    showToast(message, tone);
  }
}

function syncDirtyBadge() {
  el.dirtyIndicator.classList.toggle("hidden", !(state.dirty || state.planDirty));
}

function setDirty(flag) {
  state.dirty = flag;
  syncDirtyBadge();
}

function setPlanDirty(flag) {
  state.planDirty = flag;
  syncDirtyBadge();
}

async function invoke(cmd, args = {}) {
  if (!tauriCore?.invoke) {
    throw new Error("Tauri runtime unavailable. Run `cargo run --manifest-path apps/desktop/src-tauri/Cargo.toml`.");
  }
  return tauriCore.invoke(cmd, args);
}

async function confirmDiscardIfDirty(actionLabel, flag = state.dirty) {
  if (!flag) return true;
  try {
    return await invoke("confirm_discard_cmd", {
      message: `Discard unsaved edits before ${actionLabel}?`,
    });
  } catch {
    return window.confirm(`Discard unsaved edits before ${actionLabel}?`);
  }
}

function makeEl(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function badgeMeta(tag) {
  switch (tag) {
    case "observed_log":
      return ["badge-observed", "Observed"];
    case "observed_trace":
      return ["badge-observed", "Observed trace"];
    case "established_geometry":
      return ["badge-geometry", "Geometry"];
    case "verified_synthetic_plan":
      return ["badge-geometry", "Verified plan"];
    case "inferred":
      return ["badge-inferred", "Inferred"];
    case "unverified_synthetic_fallback":
      return ["badge-ambiguous", "Unverified fallback"];
    default:
      return ["badge-unknown", "Unknown"];
  }
}

function makeBadge(tag) {
  const [cls, text] = badgeMeta(tag);
  return makeEl("span", `badge ${cls}`, text);
}

function makeMatchStatusBadge(status) {
  switch (status) {
    case "confirmed":
      return makeEl("span", "badge badge-geometry", "Confirmed");
    case "partially_matched":
      return makeEl("span", "badge badge-partial", "Partially matched");
    case "ambiguous":
      return makeEl("span", "badge badge-ambiguous", "Ambiguous");
    case "unmatched":
      return makeEl("span", "badge badge-unknown", "Unmatched");
    case "unverified":
      return makeEl("span", "badge badge-unverified", "Unverified");
    default:
      return null;
  }
}

function formatUnits(scene) {
  if (!scene) return "Not loaded";
  if (scene.units.status === "known") {
    return `${scene.units.unit_name} ($INSUNITS=${scene.units.insunits_code})`;
  }
  if (scene.units.status === "conflicting") {
    return `Conflicting ($INSUNITS=${scene.units.insunits_code})`;
  }
  return "Unknown";
}

function activeDocumentBundle() {
  if (state.mode === "plan") {
    return state.planPayload
      ? {
          lesson: state.planPayload.lesson,
          scene: state.planPayload.scene,
          scene_svg: state.planPayload.scene_svg,
          feature_graph: state.planPayload.feature_graph,
          defects: state.planPayload.defects,
        }
      : { lesson: null, scene: null, scene_svg: null, feature_graph: null, defects: null };
  }
  if (state.mode === "trace") {
    return state.tracePayload
      ? {
          lesson: null,
          scene: state.tracePayload.scene,
          scene_svg: state.tracePayload.scene_svg,
          feature_graph: state.tracePayload.feature_graph,
          defects: state.tracePayload.defects,
        }
      : { lesson: null, scene: null, scene_svg: null, feature_graph: null, defects: null };
  }
  if (state.mode === "log") {
    return state.payload
      ? {
          lesson: state.payload.lesson,
          scene: state.payload.scene,
          scene_svg: state.payload.scene_svg,
          feature_graph: state.payload.feature_graph,
          defects: state.payload.defects,
        }
      : { lesson: null, scene: null, scene_svg: null, feature_graph: null, defects: null };
  }
  return { lesson: null, scene: null, scene_svg: null, feature_graph: null, defects: null };
}

function buildRenderRequest() {
  const doc = activeDocumentBundle();
  if (!doc.lesson) return null;
  return {
    lesson: doc.lesson,
    scene: doc.scene,
    show_epistemic_badges: state.showEpistemicBadges,
    include_non_active_appendix: state.includeAppendix,
    embed_svg: true,
  };
}

function syncExportButtons() {
  const canExport = Boolean(activeDocumentBundle().lesson);
  el.btnExportJson.disabled = !canExport;
  el.btnExportMd.disabled = !canExport;
  el.btnExportHtml.disabled = !canExport;
  el.btnPrintPdf.disabled = !canExport;
}

function renderTopbarModeActions() {
  const host = el.topbarModeActions;
  host.innerHTML = "";
  const addBtn = (label, primary, onClick, disabled = false) => {
    const btn = makeEl("button", primary ? "btn btn-primary" : "btn", label);
    btn.type = "button";
    btn.disabled = disabled;
    btn.addEventListener("click", onClick);
    host.appendChild(btn);
  };

  if (state.mode === "plan") {
    addBtn("Open .dxf", true, () => handlePickPlanDxf());
    addBtn("Attach kb.json", false, () => handlePickPlanKb());
    addBtn("Load s01", false, () => loadSamplePlan("s01"));
    addBtn("Load f3", false, () => loadSamplePlan("f3"));
  } else if (state.mode === "log") {
    addBtn("Open .log", true, () => handlePickFile("log"));
    addBtn("Attach .dxf", false, () => handlePickFile("dxf"));
    addBtn("Open .json", false, () => handlePickFile("lesson_json"));
    addBtn("Load sample", false, loadSampleSession);
  } else if (state.mode === "kb") {
    addBtn("Open kb.json", true, () => handlePickKbOpen());
    addBtn("Build folder", false, () => handleBuildKbFromFolder());
    addBtn("Apply feedback", false, () => handleApplyKbFeedback(), !state.kbPath);
    addBtn("Save kb.json", false, () => handleSaveKb(), !state.kb);
  } else if (state.mode === "trace") {
    addBtn("Open events.jsonl", true, () => handlePickTrace());
  }
}

function switchMode(mode) {
  if (!MODE_LABELS[mode]) return;
  stopPlayback();
  state.mode = mode;
  el.activeModeLabel.textContent = MODE_LABELS[mode];
  document.querySelectorAll(".nav-item").forEach((b) => {
    b.classList.toggle("active", b.dataset.mode === mode);
  });
  document.querySelectorAll(".side-context").forEach((p) => {
    p.classList.toggle("hidden", p.id !== `side-${mode}`);
  });
  document.querySelectorAll(".mode-view").forEach((v) => {
    const active = v.id === `view-${mode}`;
    v.classList.toggle("hidden", !active);
    v.classList.toggle("active", active);
  });
  state.selectedAnalysisKey = null;
  state.defectHandles.clear();
  state.highlightedHandles.clear();
  state.ambiguousHandles.clear();

  renderTopbarModeActions();
  syncDirtyBadge();
  syncExportButtons();
  renderInspectorForActiveMode();
  renderTimelineBar();
  persistPrefs();
}

function activateRightTab(tabName) {
  state.rightTab = tabName;
  document.querySelectorAll(".tab").forEach((t) => {
    const active = t.dataset.tab === tabName;
    t.classList.toggle("active", active);
    t.setAttribute("aria-selected", String(active));
  });
  document.querySelectorAll(".tab-panel").forEach((p) => {
    p.classList.toggle("active", p.id === `tab-${tabName}`);
  });
}

function renderInspectorForActiveMode() {
  renderSvg();
  renderAnalysisPanel();
  if (state.mode === "log") {
    renderRawLog();
    highlightSelectedStep();
  } else {
    renderRawLog();
  }
  if (activeDocumentBundle().lesson) {
    refreshExports();
  } else {
    el.htmlPreviewFrame.srcdoc = "";
    el.mdPreviewPre.textContent = "Select Plan and teach or Log lesson with a loaded session to preview output.";
  }
}

/* ---------------- Persistence & layout ---------------- */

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
    last_dxf_path: state.planPayload?.dxf_path || state.payload?.dxf_path || state.prefs?.last_dxf_path || null,
    last_lesson_path: state.prefs?.last_lesson_path || null,
    last_kb_path: state.kbPath || state.planPayload?.kb_path || state.prefs?.last_kb_path || null,
    last_trace_path: state.tracePayload?.trace_path || state.prefs?.last_trace_path || null,
    active_mode: state.mode,
    pane_left_w: state.prefs?.pane_left_w ?? 256,
    pane_right_w: state.prefs?.pane_right_w ?? 448,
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
    el.chkPlanBadges.checked = state.showEpistemicBadges;
    el.chkAppendix.checked = state.includeAppendix;
    el.chkPlanAppendix.checked = state.includeAppendix;
    applyPaneWidths(prefs.pane_left_w, prefs.pane_right_w);
    applyPaneLayout();
    if (prefs.last_log_path) {
      el.recentWrap.classList.remove("hidden");
      el.btnRestoreRecent.textContent = baseName(prefs.last_log_path);
      el.btnRestoreRecent.title = prefs.last_log_path;
    }
    if (prefs.active_mode && MODE_LABELS[prefs.active_mode]) {
      switchMode(prefs.active_mode);
    }
  } catch {
    // Ignore missing prefs on first launch.
  }
}

/* ---------------- Mode 1: Plan & teach ---------------- */

async function loadPlanSession(dxfPath, kbPath = null, selectedPlanId = null) {
  if (!(await confirmDiscardIfDirty("loading another drawing plan", state.planDirty))) return;
  setStatus(`Analyzing DXF and synthesizing plan: ${baseName(dxfPath)}`);
  try {
    const payload = await invoke("load_plan_session_cmd", {
      request: {
        dxf_path: dxfPath,
        kb_path: kbPath || null,
        selected_plan_id: selectedPlanId || null,
        title: null,
      },
    });
    state.planPayload = payload;
    state.planSelectedId = payload.plan_set.selected_plan_id;
    state.planSelectedStepId = payload.lesson.steps[0]?.step_id ?? null;
    setPlanDirty(false);
    renderPlanView();
    if (state.mode === "plan") {
      renderInspectorForActiveMode();
    }
    syncExportButtons();
    persistPrefs();
    const count = payload.plan_set.plans.length;
    setStatus(
      `Planned ${count} ${count === 1 ? "candidate" : "candidates"} for ${baseName(dxfPath)} (${payload.scene.entities.length} entities, ${payload.feature_graph.relations.length} relations, ${payload.defects.defects.length} defects)`,
      "ok"
    );
  } catch (err) {
    setStatus(`Plan analysis failed: ${err}`, "error");
  }
}

async function loadSamplePlan(sample = "s01") {
  if (!(await confirmDiscardIfDirty("loading a sample drawing", state.planDirty))) return;
  setStatus(`Loading sample ${sample} DXF`);
  try {
    const payload = await invoke("load_sample_plan_cmd", { sample });
    state.planPayload = payload;
    state.planSelectedId = payload.plan_set.selected_plan_id;
    state.planSelectedStepId = payload.lesson.steps[0]?.step_id ?? null;
    setPlanDirty(false);
    renderPlanView();
    if (state.mode === "plan") {
      renderInspectorForActiveMode();
      if (sample === "f3") {
        activateRightTab("analysis");
        state.analysisTab = "defects";
        syncAnalysisTabs();
        renderAnalysisPanel();
      }
    }
    syncExportButtons();
    setStatus(
      `Loaded ${sample} sample (${payload.scene.entities.length} entities, ${payload.feature_graph.relations.length} relations, ${payload.defects.defects.length} defects)`,
      "ok"
    );
  } catch (err) {
    setStatus(`Sample plan load failed: ${err}`, "error");
  }
}

async function selectCandidatePlan(planId) {
  const p = state.planPayload;
  if (!p || p.plan_set.selected_plan_id === planId && state.planSelectedId === planId) return;
  if (!(await confirmDiscardIfDirty("switching candidate plans", state.planDirty))) return;
  try {
    const lesson = await invoke("select_plan_lesson_cmd", {
      planSet: p.plan_set,
      scene: p.scene,
      planId,
      title: null,
    });
    p.lesson = lesson;
    state.planSelectedId = planId;
    state.planSelectedStepId = lesson.steps[0]?.step_id ?? null;
    setPlanDirty(false);
    renderPlanView();
    await refreshExports();
    setStatus(`Switched active plan to ${planId}`, "ok");
  } catch (err) {
    setStatus(`Failed to switch plan: ${err}`, "error");
  }
}

async function handlePickPlanDxf() {
  try {
    const path = await invoke("pick_file_cmd", { kind: "dxf" });
    if (path) await loadPlanSession(path, state.planPayload?.kb_path || state.kbPath || null);
  } catch (err) {
    setStatus(`File picker error: ${err}`, "error");
  }
}

async function handlePickPlanKb() {
  try {
    const path = await invoke("pick_file_cmd", { kind: "kb_json" });
    if (!path) return;
    if (state.planPayload?.dxf_path) {
      await loadPlanSession(state.planPayload.dxf_path, path);
    } else {
      state.kbPath = path;
      state.kb = await invoke("load_kb_cmd", { path });
      renderKbView();
      setStatus(`Loaded knowledge base ${baseName(path)}; open a .DXF to apply it`, "ok");
    }
  } catch (err) {
    setStatus(`KB load failed: ${err}`, "error");
  }
}

function renderPlanView() {
  const p = state.planPayload;
  const hasPlan = Boolean(p);
  el.planEmpty.classList.toggle("hidden", hasPlan);
  el.planContent.classList.toggle("hidden", !hasPlan);
  if (!hasPlan) return;

  const { scene, feature_graph: fg, defects, plan_set: ps, lesson } = p;
  const selected = ps.plans.find((pl) => pl.plan_id === state.planSelectedId) || ps.plans[0];

  el.planMetaDxf.textContent = baseName(p.dxf_path);
  el.planMetaKb.textContent = p.kb_path
    ? `${baseName(p.kb_path)} (${p.kb_motif_count} motifs)`
    : "Empty (pure peel)";
  el.planMetaUnits.textContent = formatUnits(scene);
  el.planMetaEntities.textContent = String(scene.entities.length);
  el.planMetaRelations.textContent = String(fg.relations.length);
  el.planMetaDefects.textContent = String(defects.defects.length);

  el.statPlanEntities.textContent = String(scene.entities.length);
  el.statPlanUnits.textContent = scene.units.status === "known" ? scene.units.unit_name : scene.units.status;
  el.statPlanRelations.textContent = String(fg.relations.length);
  el.statPlanTol.textContent = `tol ${fg.linear_tolerance.toExponential(1)}`;
  el.statPlanDefects.textContent = String(defects.defects.length);
  const defectKinds = Object.keys(defects.defect_counts).length;
  el.statPlanDefectMeta.textContent = defects.defects.length
    ? `${defectKinds} ${defectKinds === 1 ? "kind" : "kinds"}`
    : "None detected";
  el.statPlanCount.textContent = String(ps.plans.length);
  el.statPlanKb.textContent = p.kb_path ? `${p.kb_exercise_count} KB exercises` : "Pure peel";

  el.planSelectorList.innerHTML = "";
  el.planSelectorList.classList.remove("muted");
  ps.plans.forEach((plan) => {
    const btn = makeEl("button", plan.plan_id === selected?.plan_id ? "plan-option active" : "plan-option");
    btn.type = "button";
    btn.title = plan.label;
    const matchParen = /^(.*?)\s*\(([^)]+)\)\s*$/.exec(plan.label);
    const shortTitle = matchParen ? matchParen[1] : plan.label;
    const subDetail = matchParen ? matchParen[2] : "";
    const top = makeEl("div", "plan-option-top");
    top.append(
      makeEl("span", "", shortTitle),
      makeEl("span", "mono", String(plan.score.total_milli))
    );
    btn.appendChild(top);
    if (subDetail) {
      btn.appendChild(makeEl("div", "plan-option-sub", subDetail));
    }
    const meta = makeEl(
      "div",
      "plan-option-meta",
      `${plan.steps.length} steps · ${plan.validation.matched_entity_count}/${plan.validation.target_entity_count} match · ${plan.kb_observed_support} refs`
    );
    btn.appendChild(meta);
    btn.addEventListener("click", () => selectCandidatePlan(plan.plan_id));
    el.planSelectorList.appendChild(btn);
  });

  if (selected) {
    el.planDisclosureText.textContent = ps.multiple_valid_plans_available
      ? `Multiple valid plans match this target (${ps.plans.length} candidates). Synthesized by 2D replay equivalence; never claimed historical.`
      : `Synthetic plan (${selected.label}) verified by deterministic 2D replay equivalence (is_historical: false).`;
    el.planMatchBadge.textContent = selected.validation.exact_match ? "Exact replay match" : "Partial match";
    el.planMatchBadge.className = selected.validation.exact_match ? "tag tag-ok" : "tag tag-warn";

    el.planScoreBars.innerHTML = "";
    const commonMax = Math.max(10000, selected.score.total_milli, selected.score.validity_milli);
    const rows = [
      ["Validity", selected.score.validity_milli, ""],
      ["KB alignment", selected.score.kb_alignment_milli, "muted-fill"],
      ["Economy", selected.score.economy_milli, "muted-fill"],
      ["Fallback penalty", selected.score.fallback_penalty_milli, "neg-fill"],
      ["Total score", selected.score.total_milli, ""],
    ];
    for (const [label, val, fillCls] of rows) {
      const row = makeEl("div", "score-row");
      const track = makeEl("div", "score-track");
      const fill = makeEl("div", `score-fill ${fillCls}`.trim());
      const pct = val === 0 ? 0 : Math.max(2, Math.min(100, Math.round((Math.abs(val) / Math.max(1, commonMax)) * 100)));
      fill.style.transform = `scaleX(${pct / 100})`;
      track.appendChild(fill);
      row.append(makeEl("span", "score-label", label), track, makeEl("span", "score-val", String(val)));
      el.planScoreBars.appendChild(row);
    }
  }

  el.planAmbiguities.innerHTML = "";
  if (ps.ambiguity_notes?.length) {
    el.planAmbiguities.classList.remove("hidden");
    for (const note of ps.ambiguity_notes) {
      el.planAmbiguities.appendChild(makeEl("div", "", note));
    }
  } else {
    el.planAmbiguities.classList.add("hidden");
  }

  el.inpPlanTitle.value = lesson.title;
  el.inpPlanSubtitle.value = lesson.subtitle ?? "";
  renderPlanSteps(lesson);
}

function renderPlanSteps(lesson) {
  el.planStepsContainer.innerHTML = "";
  const stepMap = new Map(lesson.steps.map((s) => [s.step_id, s]));
  let num = 0;

  for (let secIdx = 0; secIdx < lesson.sections.length; secIdx += 1) {
    const sec = lesson.sections[secIdx];
    const secSteps = sec.step_ids.map((id) => stepMap.get(id)).filter(Boolean);
    if (!secSteps.length) continue;

    const secEl = makeEl("div", "section-block");
    const head = makeEl("div", "section-head-row");
    head.append(makeEl("span", "section-index", `${secIdx + 1}.`), makeEl("span", "", sec.title), makeBadge(sec.epistemic));
    secEl.appendChild(head);

    for (const step of secSteps) {
      num += 1;
      const card = makeEl("article", step.step_id === state.planSelectedStepId ? "step-card selected" : "step-card");
      card.dataset.stepId = step.step_id;
      card.addEventListener("click", (ev) => {
        if (ev.target.closest("textarea, input, button")) return;
        state.planSelectedStepId = step.step_id;
        el.planStepsContainer.querySelectorAll(".step-card").forEach((c) => {
          c.classList.toggle("selected", c.dataset.stepId === step.step_id);
        });
      });

      const top = makeEl("div", "step-top");
      const titleRow = makeEl("div", "step-title-row");
      titleRow.append(
        makeEl("span", "step-num", `Step ${num}`),
        makeEl("span", "cmd-tag", step.command),
        makeBadge(step.epistemic)
      );
      if (step.motif_id) titleRow.appendChild(makeEl("span", "tag tag-neutral mono", step.motif_id));
      top.appendChild(titleRow);
      card.appendChild(top);

      card.appendChild(makeEl("div", "step-summary", step.auto_summary));
      if (step.parameters.length) {
        const pills = makeEl("div", "param-pills");
        for (const p of step.parameters) {
          pills.appendChild(makeEl("span", "param-pill", `${p.label}: ${p.value}`));
        }
        card.appendChild(pills);
      }

      if (step.rationale || step.alternative_workflows?.length || step.pattern_provenance?.length) {
        const detail = makeEl("div", "step-detail-list");
        if (step.rationale) detail.appendChild(makeEl("div", "", `Rationale: ${step.rationale}`));
        if (step.alternative_workflows?.length) {
          detail.appendChild(makeEl("div", "", `Alternatives: ${step.alternative_workflows.join(" | ")}`));
        }
        if (step.pattern_provenance?.length) {
          detail.appendChild(makeEl("div", "mono", `Provenance: ${step.pattern_provenance.join(", ")}`));
        }
        card.appendChild(detail);
      }
      if (step.pitfall_warnings?.length) {
        const warn = makeEl("div", "step-detail-list warn");
        for (const w of step.pitfall_warnings) {
          warn.appendChild(makeEl("div", "", `Pitfall: ${w}`));
        }
        card.appendChild(warn);
      }

      const footer = makeEl("div", "step-footer-row");
      const note = document.createElement("textarea");
      note.className = step.instructor_note ? "note-input has-text" : "note-input";
      note.placeholder = "Instructor note";
      note.value = step.instructor_note ?? "";
      note.addEventListener("input", () => {
        const v = note.value.trim();
        step.instructor_note = v ? note.value : null;
        note.classList.toggle("has-text", Boolean(v));
        setPlanDirty(true);
        scheduleExportRefresh();
      });
      footer.appendChild(note);
      card.appendChild(footer);
      secEl.appendChild(card);
    }
    el.planStepsContainer.appendChild(secEl);
  }
}

/* ---------------- Mode 2: Log lesson (Phase 1B/2 preserved) ---------------- */

function applyManualEditsToLesson(lesson) {
  const m = state.manualEdits;
  if (m.title !== null) lesson.title = m.title;
  if (m.subtitle !== undefined) lesson.subtitle = m.subtitle;
  for (const sec of lesson.sections) {
    if (m.sectionTitles.has(sec.section_id)) sec.title = m.sectionTitles.get(sec.section_id);
  }
  for (const step of lesson.steps) {
    if (m.notes.has(step.step_id)) step.instructor_note = m.notes.get(step.step_id);
    if (m.visibleOverrides.has(step.step_id)) step.visible = m.visibleOverrides.get(step.step_id);
    if (m.displayOrder.has(step.step_id)) step.display_order = m.displayOrder.get(step.step_id);
    if (m.attachments.has(step.step_id)) step.attachments = m.attachments.get(step.step_id);
  }
}

async function loadSession(logPath, dxfPath, preserveEdits = false) {
  if (!preserveEdits && !(await confirmDiscardIfDirty("opening another session"))) return;
  setStatus(`Loading session: ${baseName(logPath)}`);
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
      state.timelineIndex = -1;
      state.timelineActive = false;
      state.checkpointDiff = null;
      stopPlayback();
    }
    renderLogAll();
    if (state.mode === "log") renderInspectorForActiveMode();
    syncExportButtons();
    renderTimelineBar();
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
    state.timelineIndex = -1;
    state.timelineActive = false;
    state.checkpointDiff = null;
    stopPlayback();
    setDirty(false);
    renderLogAll();
    if (state.mode === "log") renderInspectorForActiveMode();
    syncExportButtons();
    renderTimelineBar();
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
  setStatus(`Opening lesson IR: ${baseName(path)}`);
  try {
    const lesson = await invoke("open_lesson_json_cmd", { path });
    state.manualEdits = emptyManualEdits();
    state.payload = {
      log_path: "",
      dxf_path: null,
      lesson,
      scene: null,
      scene_svg: null,
      feature_graph: null,
      defects: null,
      step_handles: {},
      candidate_handles: {},
      raw_lines: [],
      observed_commands: Array.from(new Set(lesson.steps.map((s) => s.command))).sort(),
      default_filtered_commands: [],
    };
    const firstActive = lesson.steps.find((s) => s.visible) || lesson.steps[0];
    state.selectedStepId = firstActive?.step_id ?? null;
    if (state.prefs) state.prefs.last_lesson_path = path;
    setDirty(false);
    if (state.mode !== "log") switchMode("log");
    renderLogAll();
    renderInspectorForActiveMode();
    syncExportButtons();
    renderTimelineBar();
    persistPrefs();
    setStatus(`Opened saved lesson (${lesson.steps.length} steps)`, "ok");
  } catch (err) {
    setStatus(`Open lesson failed: ${err}`, "error");
  }
}

function renderLogAll() {
  const hasSession = Boolean(state.payload);
  el.btnApplyTemplate.disabled = !hasSession;
  el.btnSaveTemplate.disabled = !hasSession;
  el.editorEmpty.classList.toggle("hidden", hasSession);
  el.editorContent.classList.toggle("hidden", !hasSession);
  if (!hasSession) return;
  renderMetadata();
  renderFilterChips();
  renderGaps();
  renderEditor();
  applySearchFilter();
}

function renderMetadata() {
  const { lesson, scene } = state.payload;
  el.metaLog.textContent = lesson.source_log
    ? `${lesson.source_log.file_name} (${lesson.source_log.byte_len} B · ${lesson.source_log.sha256.slice(0, 10)})`
    : (state.payload.log_path || "None (from .json)");
  el.metaDxf.textContent = lesson.source_dxf
    ? `${lesson.source_dxf.file_name} (${lesson.source_dxf.byte_len} B)`
    : "None";
  el.metaUnits.textContent = formatUnits(scene);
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
  return Boolean(state.useDefaultFilter && state.payload.default_filtered_commands.includes(cmd));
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
    const btn = makeEl("button", filtered ? "cmd-chip filtered" : "cmd-chip", cmd);
    btn.type = "button";
    btn.disabled = !canRefilter;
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
    el.gapsList.appendChild(makeEl("li", "muted", "No gaps reported"));
    return;
  }
  for (const gap of gaps) {
    const li = document.createElement("li");
    li.append(makeEl("code", "", gap.code), document.createTextNode(`: ${gap.message}`));
    el.gapsList.appendChild(li);
  }
}

function stepMatchesQuery(step, q) {
  if (!q) return true;
  const hay = [
    step.step_id, step.command, step.auto_summary, step.instructor_note || "",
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
    const secEl = makeEl("div", "section-block");
    const head = makeEl("div", "section-head-row");
    if (secObj) {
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
      head.append(makeEl("span", "section-index", `${numLabel}.`), titleInp);
    } else {
      head.appendChild(makeEl("span", "muted", "Unassigned and non-active commands"));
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

  sections.forEach((g, i) => appendSection(g.sec, i + 1, g.sec.epistemic, g.steps));
  const remaining = lesson.steps
    .filter((s) => !rendered.has(s.step_id) && (state.showHiddenInEditor || s.visible) && stepMatchesQuery(s, q))
    .sort((a, b) => a.display_order - b.display_order);
  if (remaining.length) appendSection(null, "", null, remaining);
  el.searchCount.textContent = q ? `${shownCount} match${shownCount === 1 ? "" : "es"}` : `${lesson.steps.length} total`;
}

function renderStepCard(step, displayNum) {
  const card = makeEl("article", "step-card");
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

  const top = makeEl("div", "step-top");
  const titleRow = makeEl("div", "step-title-row");
  if (displayNum !== null) titleRow.appendChild(makeEl("span", "step-num", `Step ${displayNum}`));
  titleRow.append(makeEl("span", "cmd-tag", step.command), makeBadge(step.epistemic));
  const matchBadge = makeMatchStatusBadge(step.match_status);
  if (matchBadge) titleRow.appendChild(matchBadge);
  if (step.lifecycle !== "active") {
    titleRow.appendChild(makeEl("span", "badge badge-lifecycle", step.lifecycle.replaceAll("_", " ")));
  }

  const actions = makeEl("div", "step-actions");
  const btnUp = makeEl("button", "btn-xs", "↑");
  btnUp.type = "button";
  btnUp.title = "Move step up";
  btnUp.addEventListener("click", () => moveStep(step.step_id, -1));
  const btnDown = makeEl("button", "btn-xs", "↓");
  btnDown.type = "button";
  btnDown.title = "Move step down";
  btnDown.addEventListener("click", () => moveStep(step.step_id, 1));
  const btnVis = makeEl("button", step.visible ? "btn-xs active" : "btn-xs", step.visible ? "Visible" : "Hidden");
  btnVis.type = "button";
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
  card.append(top, makeEl("div", "step-summary", step.auto_summary));

  const src = makeEl("div", "step-source");
  src.textContent = `${step.step_id} · `;
  if (step.line_start > 0) {
    const jumpBtn = makeEl("button", "link-btn", `lines ${step.line_start}–${step.line_end}`);
    jumpBtn.type = "button";
    jumpBtn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      jumpToLog(step);
    });
    src.appendChild(jumpBtn);
  } else {
    src.appendChild(document.createTextNode("synthetic"));
  }
  card.appendChild(src);

  if (step.match_explanation) card.appendChild(makeEl("div", "match-rationale", step.match_explanation));
  if (step.candidate_handles?.length) {
    card.appendChild(makeEl("div", "match-rationale", `Ambiguous candidates: ${step.candidate_handles.join(", ")}`));
  }
  if (step.explanation) {
    const expBox = makeEl("div", "ai-explanation");
    expBox.append(
      makeEl("strong", "", `Explanation (${step.explanation.provider_label} · ${step.explanation.status}): `),
      document.createTextNode(step.explanation.prose)
    );
    const actRow = makeEl("div", "ai-explanation-actions");
    const btnAcc = makeEl("button", "btn-xs", "Accept");
    btnAcc.type = "button";
    btnAcc.addEventListener("click", (ev) => {
      ev.stopPropagation();
      step.explanation.status = "accepted";
      setDirty(true);
      renderEditor();
      scheduleExportRefresh();
    });
    const btnRej = makeEl("button", "btn-xs", "Reject");
    btnRej.type = "button";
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
    const pills = makeEl("div", "param-pills");
    for (const p of step.parameters) pills.appendChild(makeEl("span", "param-pill", `${p.label}: ${p.value}`));
    card.appendChild(pills);
  }
  if (step.geometry_refs.length) {
    const ul = makeEl("ul", "geom-list");
    for (const g of step.geometry_refs) ul.appendChild(makeEl("li", "", g));
    card.appendChild(ul);
  }

  const footer = makeEl("div", "step-footer-row");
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
  const btnAttach = makeEl("button", "btn-xs", "Attach image");
  btnAttach.type = "button";
  btnAttach.addEventListener("click", () => attachScreenshotToStep(step));
  if (state.templateSnippets.length) {
    const snipSel = document.createElement("select");
    snipSel.className = "btn-xs snippet-select";
    snipSel.ariaLabel = "Insert annotation snippet";
    snipSel.appendChild(new Option("Insert snippet", ""));
    state.templateSnippets.forEach((sn, idx) => {
      snipSel.appendChild(new Option(sn.length > 34 ? `${sn.slice(0, 34)}…` : sn, String(idx)));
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
    const list = makeEl("div", "attachments-grid");
    attachments.forEach((att, idx) => {
      const row = makeEl("div", "att-card");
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
      const btnDel = makeEl("button", "btn-xs", "Remove");
      btnDel.type = "button";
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

/* ---------------- Mode 3: Knowledge base ---------------- */

async function handlePickKbOpen() {
  try {
    const path = await invoke("pick_file_cmd", { kind: "kb_json" });
    if (!path) return;
    state.kb = await invoke("load_kb_cmd", { path });
    state.kbPath = path;
    renderTopbarModeActions();
    renderKbView();
    persistPrefs();
    setStatus(`Loaded knowledge base ${baseName(path)} (${state.kb.motifs ? Object.keys(state.kb.motifs).length : 0} motifs)`, "ok");
  } catch (err) {
    setStatus(`Open KB failed: ${err}`, "error");
  }
}

async function handleBuildKbFromFolder() {
  try {
    const dir = await invoke("pick_folder_cmd", { title: "Select Staged Exercises Directory" });
    if (!dir) return;
    state.kb = await invoke("build_kb_cmd", { exercisesDir: dir, feedbackPath: null });
    state.kbPath = null;
    renderTopbarModeActions();
    renderKbView();
    setStatus(`Compiled KB from ${baseName(dir)} (${state.kb.source_exercise_ids.length} exercise(s))`, "ok");
  } catch (err) {
    setStatus(`KB build failed: ${err}`, "error");
  }
}

async function handleApplyKbFeedback() {
  if (!state.kbPath) {
    setStatus("Save or open a kb.json file before folding a feedback ledger", "error");
    return;
  }
  try {
    const ledgerPath = await invoke("pick_file_cmd", { kind: "feedback_json" });
    if (!ledgerPath) return;
    state.kb = await invoke("apply_kb_feedback_cmd", { kbPath: state.kbPath, ledgerPath });
    renderKbView();
    setStatus(`Applied feedback ledger ${baseName(ledgerPath)} (${state.kb.applied_feedback_ids.length} folded)`, "ok");
  } catch (err) {
    setStatus(`Feedback fold failed: ${err}`, "error");
  }
}

async function handleSaveKb() {
  if (!state.kb) return;
  try {
    const saved = await invoke("save_kb_dialog_cmd", { kb: state.kb, suggestedName: "cadl" });
    if (saved) {
      state.kbPath = saved;
      renderTopbarModeActions();
      renderKbView();
      persistPrefs();
      setStatus(`Saved canonical KB JSON to ${saved}`, "ok");
    }
  } catch (err) {
    setStatus(`Save KB failed: ${err}`, "error");
  }
}

function renderKbView() {
  const kb = state.kb;
  el.kbEmpty.classList.toggle("hidden", Boolean(kb));
  el.kbContent.classList.toggle("hidden", !kb);
  if (!kb) return;

  const motifs = Object.values(kb.motifs || {});
  const pitfalls = Object.values(kb.pitfalls || {});
  const rules = Object.values(kb.motif_grammar || {});
  const thresholds = Object.entries(kb.defect_thresholds || {});

  el.kbMetaFile.textContent = state.kbPath ? baseName(state.kbPath) : "Unsaved build";
  el.kbMetaSchema.textContent = `${kb.schema_version}`;
  el.kbMetaExercises.textContent = String(kb.source_exercise_ids.length);
  el.kbMetaMotifs.textContent = String(motifs.length);
  el.kbMetaPitfalls.textContent = String(pitfalls.length);
  el.kbMetaFeedback.textContent = String(kb.applied_feedback_ids.length);

  el.statKbExercises.textContent = String(kb.source_exercise_ids.length);
  el.statKbDags.textContent = String(Object.keys(kb.dags || {}).length);
  el.statKbMotifs.textContent = String(motifs.length);
  el.statKbRules.textContent = `${rules.length} grammar rules`;
  el.statKbPitfalls.textContent = String(pitfalls.length);
  el.statKbThresholds.textContent = `${thresholds.length} threshold overrides`;

  // Motifs panel
  el.kbPanelMotifs.innerHTML = "";
  if (!motifs.length) {
    el.kbPanelMotifs.appendChild(makeEl("div", "card muted", "No motifs mined yet. Record exercises with Cadl.Autocad.Live to populate this catalog."));
  } else {
    for (const m of motifs) {
      const card = makeEl("section", "card");
      const head = makeEl("div", "card-head");
      head.append(makeEl("h2", "mono", m.motif_id), makeEl("span", "tag tag-neutral", `${m.workflows?.length || 0} variant(s)`));
      card.appendChild(head);
      if (m.title) card.appendChild(makeEl("div", "card-desc", m.title));
      for (const v of (m.workflows || [])) {
        const row = makeEl("div", "variant-row");
        const left = makeEl("div", "");
        const seq = Array.isArray(v.step_templates)
          ? v.step_templates.map((st) => st.command).join(" → ")
          : "";
        left.append(
          makeEl("div", "mono", v.variant_id),
          makeEl("div", "muted", v.label || seq || "Workflow variant")
        );
        const right = makeEl("div", "kb-card-meta");
        const vStatus = v.validity?.status || "unknown";
        right.append(
          makeEl("span", vStatus === "geometrically_valid" ? "tag tag-ok" : "tag tag-warn", `Validity: ${vStatus.replaceAll("_", " ")}`),
          makeEl("span", "tag tag-neutral mono", `Observed: ${v.observed_frequency?.support_count ?? 0}`)
        );
        row.append(left, right);
        card.appendChild(row);
      }
      el.kbPanelMotifs.appendChild(card);
    }
  }

  // Pitfalls panel
  el.kbPanelPitfalls.innerHTML = "";
  if (!pitfalls.length) {
    el.kbPanelPitfalls.appendChild(makeEl("div", "card muted", "No pitfalls recorded in this knowledge base."));
  } else {
    for (const p of pitfalls) {
      const card = makeEl("section", "card");
      const head = makeEl("div", "card-head");
      head.append(makeEl("h2", "", p.title || p.pitfall_id), makeEl("span", "tag tag-warn", String(p.category || "pitfall").replaceAll("_", " ")));
      card.append(head, makeEl("div", "card-desc", p.drafting_mistake || "Observed drafting mistake"));
      if (p.consequence) card.appendChild(makeEl("div", "match-rationale", `Consequence: ${p.consequence}`));
      if (p.preventive_guidance) card.appendChild(makeEl("div", "match-rationale", `Prevention: ${p.preventive_guidance}`));
      if (p.recovery_operations?.length) {
        card.appendChild(makeEl("div", "analysis-item-meta", `Recovery: ${p.recovery_operations.join(" → ")} · observed ${p.observed_support_count ?? 0}x`));
      }
      el.kbPanelPitfalls.appendChild(card);
    }
  }

  // Grammar & thresholds panel
  el.kbPanelGrammar.innerHTML = "";
  const thCard = makeEl("section", "card");
  thCard.appendChild(makeEl("h2", "", "Defect threshold overrides"));
  if (!thresholds.length) {
    thCard.appendChild(makeEl("p", "card-desc muted", "Using default scale-relative DefectDetector tolerances."));
  } else {
    const tbl = makeEl("table", "data-table");
    const tb = document.createElement("tbody");
    for (const [k, v] of thresholds) {
      const tr = document.createElement("tr");
      tr.append(makeEl("td", "mono", k), makeEl("td", "col-num", String(v)));
      tb.appendChild(tr);
    }
    tbl.appendChild(tb);
    thCard.appendChild(tbl);
  }
  el.kbPanelGrammar.appendChild(thCard);

  const grCard = makeEl("section", "card");
  grCard.appendChild(makeEl("h2", "", `Motif grammar rules (${rules.length})`));
  if (!rules.length) {
    grCard.appendChild(makeEl("p", "card-desc muted", "No grammar rules compiled yet."));
  } else {
    const list = makeEl("div", "stack-list");
    for (const r of rules) {
      const row = makeEl("div", "variant-row");
      row.append(makeEl("span", "mono", r.rule_id), makeEl("span", "muted", r.description || r.target_motif_id || ""));
      list.appendChild(row);
    }
    grCard.appendChild(list);
  }
  el.kbPanelGrammar.appendChild(grCard);
}

/* ---------------- Mode 4: Live trace ---------------- */

let traceReqId = 0;

async function loadTrace(path, atSeq = null, { includeEvents = null } = {}) {
  const reqId = ++traceReqId;
  const sameTrace = Boolean(
    state.tracePayload &&
    state.tracePayload.trace_path === path &&
    Array.isArray(state.tracePayload.events) &&
    state.tracePayload.events.length > 0
  );
  const fetchEvents = includeEvents ?? !(atSeq !== null && sameTrace);
  setStatus(`Replaying trace: ${baseName(path)}${atSeq !== null ? ` through seq ${atSeq}` : ""}`);
  try {
    const payload = await invoke("load_trace_cmd", {
      tracePath: path,
      atSeq,
      includeEvents: fetchEvents,
    });
    if (reqId !== traceReqId) return false;
    if (!fetchEvents && sameTrace && state.tracePayload) {
      payload.events = state.tracePayload.events;
    }
    state.tracePayload = payload;
    state.traceAtSeq = atSeq !== null ? atSeq : (payload.max_seq ?? null);
    renderTraceView({ reuseRows: !fetchEvents });
    if (state.mode === "trace") {
      renderInspectorForActiveMode();
      renderTimelineBar();
    }
    persistPrefs();
    setStatus(
      `Replayed ${payload.timeline.event_count}/${payload.total_events} events · ${payload.timeline.entities ? Object.keys(payload.timeline.entities).length : 0} entities`,
      payload.timeline.warnings.length ? "" : "ok"
    );
    return true;
  } catch (err) {
    if (reqId !== traceReqId) return false;
    setStatus(`Trace replay failed: ${err}`, "error");
    return false;
  }
}

async function handlePickTrace() {
  try {
    const path = await invoke("pick_file_cmd", { kind: "trace_jsonl" });
    if (path) await loadTrace(path, null, { includeEvents: true });
  } catch (err) {
    setStatus(`File picker error: ${err}`, "error");
  }
}

function renderTraceView({ reuseRows = false } = {}) {
  const tp = state.tracePayload;
  el.traceEmpty.classList.toggle("hidden", Boolean(tp));
  el.traceContent.classList.toggle("hidden", !tp);
  if (!tp) return;

  const tl = tp.timeline;
  el.traceMetaFile.textContent = baseName(tp.trace_path);
  el.traceMetaSession.textContent = tl.session_id;
  el.traceMetaRelease.textContent = tp.manifest?.autocad_release || "—";
  el.traceMetaClr.textContent = tp.manifest?.host_clr ? String(tp.manifest.host_clr) : "—";
  el.traceMetaStatus.textContent = String(tl.status || "—");
  el.traceMetaSha.textContent = tl.state_sha256 ? tl.state_sha256.slice(0, 14) : "—";
  el.traceMetaSha.title = tl.state_sha256 || "";

  el.statTraceEvents.textContent = String(tl.event_count);
  el.statTraceSeq.textContent = tp.at_seq !== null ? `Cutoff seq ${tp.at_seq}` : `Max seq ${tp.max_seq ?? 0}`;
  el.statTraceCompleted.textContent = String(tl.completed_command_count);
  el.statTraceCancelled.textContent = `${tl.cancelled_command_count} cancelled · ${tl.failed_command_count} failed`;
  el.statTraceEntities.textContent = String(Object.keys(tl.entities || {}).length);
  const kfChecks = tl.keyframe_checks || [];
  const kfMatched = kfChecks.filter((k) => k.matched).length;
  el.statTraceKeyframes.textContent = `${kfMatched}/${kfChecks.length} keyframes verified`;
  el.statTraceWarnings.textContent = String(tl.warnings.length);
  el.statTraceOpen.textContent = `${tl.open_commands.length} open commands`;

  el.traceKeyframeList.innerHTML = "";
  el.traceKeyframeList.classList.remove("muted");
  if (!kfChecks.length) {
    el.traceKeyframeList.textContent = "No keyframes replayed yet";
  } else {
    for (const kf of kfChecks) {
      const row = makeEl("div", "keyframe-row");
      row.append(
        makeEl("span", "", `seq ${kf.seq}`),
        makeEl("span", kf.matched ? "tag tag-ok" : "tag tag-err", kf.matched ? "Match" : "Mismatch")
      );
      row.title = `expected=${kf.expected_sha256}\nactual=${kf.actual_sha256}`;
      el.traceKeyframeList.appendChild(row);
    }
  }

  const allWarnings = [...tl.warnings, ...tp.manifest_notes];
  el.traceWarningsBox.classList.toggle("hidden", allWarnings.length === 0);
  el.traceWarningsList.innerHTML = "";
  for (const w of allWarnings) {
    el.traceWarningsList.appendChild(makeEl("li", "", w));
  }

  const cutoff = tp.at_seq !== null ? tp.at_seq : (tp.max_seq ?? Infinity);
  if (reuseRows && el.traceTbody.rows.length === tp.events.length) {
    el.traceTbody.querySelectorAll("tr").forEach((tr) => {
      tr.classList.toggle("selected", Number(tr.dataset.seq) === cutoff);
    });
    return;
  }
  el.traceTbody.innerHTML = "";
  for (const ev of tp.events) {
    const tr = document.createElement("tr");
    tr.dataset.seq = String(ev.seq);
    if (ev.seq === cutoff) tr.classList.add("selected");
    tr.append(
      makeEl("td", "col-num", String(ev.seq)),
      makeEl("td", "mono", ev.kind),
      makeEl("td", "col-num", ev.command_id ?? "—"),
      makeEl("td", "mono", ev.handle || "—"),
      makeEl("td", "", ev.summary)
    );
    tr.addEventListener("click", () => loadTrace(tp.trace_path, ev.seq, { includeEvents: false }));
    el.traceTbody.appendChild(tr);
  }
}

/* ---------------- Mode 5: Host bridge ---------------- */

async function runBridgeQualification() {
  const accore = el.inpBridgeAccore.value.trim();
  const dll = el.inpBridgeDll.value.trim();
  if (!accore || !dll) {
    setStatus("Select both accoreconsole.exe and Cadl.Autocad.Core.dll first", "error");
    return;
  }
  try {
    const q = await invoke("qualify_bridge_cmd", { accorePath: accore, dllPath: dll });
    el.bridgeResult.classList.remove("hidden");
    el.bridgeResult.innerHTML = "";
    const head = makeEl("div", "card-head");
    head.append(
      makeEl("h2", "", q.qualified ? "Compatible runtime pair" : "Qualification failed"),
      makeEl("span", q.qualified ? "tag tag-ok" : "tag tag-err", q.qualified ? "Qualified" : "Blocked")
    );
    const dl = makeEl("dl", "meta-list");
    dl.style.gridTemplateColumns = "128px 1fr";
    const add = (k, v, cls = "") => dl.append(makeEl("dt", "", k), makeEl("dd", cls, v));
    add("Host CLR", String(q.host_clr || "unknown"), "mono");
    add("Worker CLR", String(q.worker_clr || "unknown"), "mono");
    add("Worker SHA-256", String(q.worker_dll_sha256 || "—"), "mono");
    if (q.reason) add("Reason", q.reason);
    el.bridgeResult.append(head, dl);
    setStatus(q.qualified ? "Host and worker CLR match" : "Host qualification refused pair", q.qualified ? "ok" : "error");
  } catch (err) {
    setStatus(`Qualification check failed: ${err}`, "error");
  }
}

async function runBridgeExtractScene() {
  const accore = el.inpBridgeAccore.value.trim();
  const dll = el.inpBridgeDll.value.trim();
  if (!accore || !dll) {
    setStatus("Select both accoreconsole.exe and Cadl.Autocad.Core.dll first", "error");
    return;
  }
  const inputPath = await invoke("pick_file_cmd", { kind: "dwg" }).catch(() => null);
  if (!inputPath) return;
  try {
    setStatus("Extracting scene on disposable copy…", "busy");
    const sc = await invoke("extract_scene_headless_cmd", { accorePath: accore, dllPath: dll, inputPath });
    el.bridgeResult.classList.remove("hidden");
    el.bridgeResult.innerHTML = "";
    const head = makeEl("div", "card-head");
    head.append(
      makeEl("h2", "", "Headless scene extracted"),
      makeEl("span", "tag tag-ok", `${(sc.entities || []).length} entities`)
    );
    const dl = makeEl("dl", "meta-list");
    dl.style.gridTemplateColumns = "128px 1fr";
    const add = (k, v, cls = "") => dl.append(makeEl("dt", "", k), makeEl("dd", cls, v));
    add("Layers", String((sc.layers || []).length), "mono");
    add("Blocks", String((sc.blocks || []).length), "mono");
    add("Units", sc.units?.unit_name || sc.units?.status || "unknown");
    add("ACADVER", String(sc.acadver || "—"), "mono");
    el.bridgeResult.append(head, dl);
    setStatus(`Extracted ${(sc.entities || []).length} entities headlessly`, "ok");
  } catch (err) {
    setStatus(`Headless extract failed: ${err}`, "error");
  }
}

async function runStudentEvaluation() {
  if (!state.payload?.log_path || !state.payload?.dxf_path) {
    setStatus("Attach both a .log and a .dxf drawing to compare against the optimal plan", "error");
    return;
  }
  const box = document.getElementById("student-eval-box");
  try {
    const ev = await invoke("evaluate_student_cmd", {
      dxfPath: state.payload.dxf_path,
      logPath: state.payload.log_path,
      kbPath: state.kbPath || null,
      allowWin1252: Boolean(el.chkWin1252?.checked),
    });
    box.classList.remove("hidden");
    box.innerHTML = "";
    const head = makeEl("div", "card-head");
    head.append(
      makeEl("h2", "", "Student vs optimal plan"),
      makeEl("span", "tag", `${ev.observed_command_total} obs / ${ev.reference_step_count} ref`)
    );
    box.append(head);
    const list = makeEl("ul", "gaps-list");
    if (!ev.findings || !ev.findings.length) {
      list.append(makeEl("li", "muted", "No constructive inefficiencies flagged (synthetic reference, not historical)."));
    } else {
      for (const f of ev.findings) {
        list.append(makeEl("li", "", `[${f.code}] ${f.message}`));
      }
    }
    box.append(list);
    setStatus(`Evaluated student workflow (${(ev.findings || []).length} finding(s))`, "ok");
  } catch (err) {
    setStatus(`Student evaluation failed: ${err}`, "error");
  }
}

/* ---------------- Right Inspector: SVG, Analysis, Raw Log, Preview ---------------- */

const BLOCKED_SVG_TAGS = new Set(["script", "style", "foreignobject", "iframe", "object", "embed"]);

function parseSafeSvg(sceneSvg) {
  const doc = new DOMParser().parseFromString(sceneSvg, "image/svg+xml");
  if (doc.querySelector("parsererror")) return null;
  const root = doc.documentElement;
  if (!root || root.localName.toLowerCase() !== "svg") return null;

  const toRemove = [];
  const stack = [root];
  while (stack.length) {
    const node = stack.pop();
    if (node.nodeType !== 1) continue;
    if (node !== root && BLOCKED_SVG_TAGS.has(node.localName.toLowerCase())) {
      toRemove.push(node);
      continue;
    }
    for (const attr of Array.from(node.attributes)) {
      const name = attr.name.toLowerCase();
      const local = attr.localName.toLowerCase();
      if (name.startsWith("on")) {
        node.removeAttributeNode(attr);
        continue;
      }
      if (local === "href") {
        const cleaned = attr.value.replace(/[\u0000-\u0020]+/g, "").toLowerCase();
        if (cleaned.startsWith("javascript:") || cleaned.startsWith("vbscript:") || cleaned.startsWith("data:")) {
          node.removeAttributeNode(attr);
        }
      }
    }
    for (const child of node.children) stack.push(child);
  }
  for (const dead of toRemove) dead.remove();
  return document.importNode(root, true);
}

function renderSvg() {
  const { scene, scene_svg } = activeDocumentBundle();
  el.svgStage.innerHTML = "";
  state.svgViewBox = null;
  if (!scene_svg || !scene) {
    el.svgInfo.textContent = "No DXF loaded";
    el.svgStage.innerHTML = '<div class="muted center-msg">Load a DXF drawing, paired session, or live trace to inspect geometry</div>';
    return;
  }
  const safeSvg = parseSafeSvg(scene_svg);
  if (!safeSvg) {
    el.svgInfo.textContent = "Invalid SVG";
    el.svgStage.appendChild(makeEl("div", "muted center-msg", "Refused to render malformed SVG preview"));
    return;
  }
  el.svgInfo.textContent = `${scene.entities.length} entities · ${scene.layers.length} layers`;
  const wrap = makeEl("div", "svg-zoom-wrap");
  wrap.appendChild(safeSvg);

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
      if (!handle || state.mode !== "log" || !state.payload) return;
      const owning = findStepsForHandle(handle);
      if (!owning.length) {
        el.svgHover.textContent = `Handle ${handle} has no matched logged step`;
        return;
      }
      const curPos = owning.indexOf(state.selectedStepId);
      const nextStepId = owning[(curPos + 1) % owning.length];
      state.selectedStepId = nextStepId;
      state.timelineActive = false;
      syncTimelineToSelection();
      highlightSelectedStep();
      const card = el.stepsContainer.querySelector(`.step-card[data-step-id="${nextStepId}"]`);
      if (card) card.scrollIntoView({ block: "nearest", behavior: "auto" });
    });
  });

  el.svgStage.appendChild(wrap);
  applySvgHighlights();
}

function applySvgHighlights() {
  el.svgStage.querySelectorAll(".cad-entity").forEach((node) => {
    const h = node.getAttribute("data-handle");
    const isHit = Boolean(h && state.highlightedHandles.has(h));
    const isCand = Boolean(h && state.ambiguousHandles.has(h));
    const isDef = Boolean(h && state.defectHandles.has(h));
    node.classList.toggle("is-highlighted", isHit && !isDef);
    node.classList.toggle("is-ambiguous", isCand && !isDef);
    node.classList.toggle("is-defect", isDef);
  });
}

function syncAnalysisTabs() {
  el.btnAnaRelations.classList.toggle("active", state.analysisTab === "relations");
  el.btnAnaDefects.classList.toggle("active", state.analysisTab === "defects");
}

function relationHandles(rel, entities) {
  const idx = [];
  const push = (v) => { if (typeof v === "number") idx.push(v); };
  push(rel.a); push(rel.b);
  push(rel.arc_entity); push(rel.bevel_entity); push(rel.parent_a); push(rel.parent_b);
  push(rel.segment_a); push(rel.segment_b);
  for (const list of [rel.entities, rel.members, rel.cutting_candidates]) {
    if (Array.isArray(list)) list.forEach(push);
  }
  if (Array.isArray(rel.pairs)) {
    rel.pairs.forEach(([i, j]) => { push(i); push(j); });
  }
  const uniq = Array.from(new Set(idx));
  return uniq.map((i) => entities[i]?.handle).filter(Boolean);
}

function renderAnalysisPanel() {
  const { scene, feature_graph: fg, defects } = activeDocumentBundle();
  el.analysisBody.innerHTML = "";
  if (!scene || !fg || !defects) {
    el.analysisMeta.textContent = "No scene loaded";
    el.analysisBody.appendChild(makeEl("div", "muted center-msg", "Load a DXF drawing to inspect relations and defects"));
    return;
  }

  if (state.analysisTab === "relations") {
    el.analysisMeta.textContent = `${fg.relations.length} relations · diag ${fg.drawing_diag.toFixed(1)}`;
    if (!fg.relations.length) {
      el.analysisBody.appendChild(makeEl("div", "muted center-msg", "No geometric relations detected"));
      return;
    }
    fg.relations.forEach((rel, i) => {
      const key = `rel-${i}`;
      const handles = relationHandles(rel, scene.entities);
      const item = makeEl("div", key === state.selectedAnalysisKey ? "analysis-item selected" : "analysis-item");
      const head = makeEl("div", "analysis-item-head");
      head.append(makeEl("span", "mono", rel.relation), makeEl("span", "tag tag-neutral mono", `${handles.length} handles`));
      item.appendChild(head);
      let desc = "";
      if (rel.distance !== undefined) desc = `Separation ${rel.distance.toFixed(3)} · overlap ${(rel.overlap_ratio ?? 0).toFixed(2)}`;
      else if (rel.radius !== undefined) desc = `Radius ${rel.radius.toFixed(3)}`;
      else if (rel.gap_distance !== undefined) desc = `Gap ${rel.gap_distance.toFixed(3)}`;
      else if (rel.step_deg !== undefined) desc = `${rel.count} items · step ${rel.step_deg.toFixed(2)}°`;
      else if (rel.step_distance !== undefined) desc = `${rel.count} items · step ${rel.step_distance.toFixed(3)}`;
      else if (rel.axis_angle_deg !== undefined) desc = `Axis ${rel.axis_angle_deg.toFixed(1)}° · ${rel.pairs?.length || 0} pairs`;
      else if (rel.angle_deg !== undefined) desc = `Frame rotation ${rel.angle_deg.toFixed(1)}°`;
      if (desc) item.appendChild(makeEl("div", "analysis-item-desc", desc));
      if (handles.length) item.appendChild(makeEl("div", "analysis-item-meta", `Handles: ${handles.join(", ")}`));
      item.addEventListener("click", () => {
        state.selectedAnalysisKey = key;
        state.defectHandles.clear();
        state.ambiguousHandles.clear();
        state.highlightedHandles = new Set(handles);
        applySvgHighlights();
        activateRightTab("svg");
        el.svgHover.textContent = `${rel.relation} · handles ${handles.join(", ") || "none"}`;
        renderAnalysisPanel();
      });
      el.analysisBody.appendChild(item);
    });
  } else {
    el.analysisMeta.textContent = `${defects.defects.length} defects`;
    if (!defects.defects.length) {
      el.analysisBody.appendChild(makeEl("div", "muted center-msg", "No defects detected"));
      return;
    }
    defects.defects.forEach((d, i) => {
      const key = `def-${i}`;
      const cls = d.severity === "error"
        ? (key === state.selectedAnalysisKey ? "analysis-item severity-error selected" : "analysis-item severity-error")
        : (key === state.selectedAnalysisKey ? "analysis-item selected" : "analysis-item");
      const item = makeEl("div", cls);
      const head = makeEl("div", "analysis-item-head");
      const tagCls = d.severity === "error" ? "tag tag-err" : (d.severity === "warning" ? "tag tag-warn" : "tag tag-neutral");
      head.append(makeEl("span", "mono", d.code), makeEl("span", tagCls, d.severity));
      item.append(head, makeEl("div", "analysis-item-desc", d.message));
      if (d.entity_handles.length) {
        item.appendChild(makeEl("div", "analysis-item-meta", `Handles: ${d.entity_handles.join(", ")}`));
      }
      item.addEventListener("click", () => {
        state.selectedAnalysisKey = key;
        state.highlightedHandles.clear();
        state.ambiguousHandles.clear();
        state.defectHandles = new Set(d.entity_handles);
        applySvgHighlights();
        activateRightTab("svg");
        el.svgHover.textContent = `${d.code} (${d.severity}) · handles ${d.entity_handles.join(", ") || "none"}`;
        renderAnalysisPanel();
      });
      el.analysisBody.appendChild(item);
    });
  }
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
  vb.x = vb.baseX; vb.y = vb.baseY; vb.w = vb.baseW; vb.h = vb.baseH;
  updateSvgViewBox();
}

function fitSvgSelected() {
  const svgEl = el.svgStage.querySelector("svg");
  const vb = state.svgViewBox;
  if (!svgEl || !vb) return;
  const nodes = Array.from(svgEl.querySelectorAll(".cad-entity.is-highlighted, .cad-entity.is-ambiguous, .cad-entity.is-defect"));
  if (!nodes.length) { fitSvgAll(); return; }
  let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
  for (const n of nodes) {
    try {
      const b = n.getBBox();
      if (b.width === 0 && b.height === 0) continue;
      minX = Math.min(minX, b.x); minY = Math.min(minY, b.y);
      maxX = Math.max(maxX, b.x + b.width); maxY = Math.max(maxY, b.y + b.height);
    } catch { /* ignore */ }
  }
  if (!Number.isFinite(minX)) { fitSvgAll(); return; }
  const pad = Math.max(maxX - minX, maxY - minY, 20) * 0.25;
  const targetW = Math.max(maxX - minX + pad * 2, vb.baseW * 0.12);
  const targetH = (targetW / vb.baseW) * vb.baseH;
  vb.x = (minX + maxX) * 0.5 - targetW * 0.5;
  vb.y = (minY + maxY) * 0.5 - targetH * 0.5;
  vb.w = targetW; vb.h = targetH;
  updateSvgViewBox();
}

function wireSvgPanZoom(svgEl) {
  let panning = false, lastX = 0, lastY = 0;
  svgEl.addEventListener("wheel", (e) => {
    e.preventDefault();
    zoomSvgAround(e.deltaY < 0 ? 0.85 : 1.18, e.clientX, e.clientY);
  }, { passive: false });
  svgEl.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    panning = true; lastX = e.clientX; lastY = e.clientY;
    el.svgStage.classList.add("is-panning");
    svgEl.setPointerCapture(e.pointerId);
  });
  svgEl.addEventListener("pointermove", (e) => {
    if (!panning || !state.svgViewBox) return;
    const rect = svgEl.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    state.svgViewBox.x -= ((e.clientX - lastX) / rect.width) * state.svgViewBox.w;
    state.svgViewBox.y -= ((e.clientY - lastY) / rect.height) * state.svgViewBox.h;
    lastX = e.clientX; lastY = e.clientY;
    updateSvgViewBox();
  });
  const endPan = () => { panning = false; el.svgStage.classList.remove("is-panning"); };
  svgEl.addEventListener("pointerup", endPan);
  svgEl.addEventListener("pointercancel", endPan);
}

function renderRawLog() {
  const lines = state.payload?.raw_lines || [];
  el.logInfo.textContent = lines.length ? `${lines.length} raw lines` : "No raw log loaded";
  el.rawLogViewer.innerHTML = "";
  if (!lines.length) {
    el.rawLogViewer.appendChild(makeEl("div", "muted center-msg", "Open a command log in Log lesson mode to inspect raw lines"));
    return;
  }
  const frag = document.createDocumentFragment();
  for (const line of lines) {
    const row = makeEl("div", "log-row");
    row.dataset.lineStart = String(line.line_start);
    row.dataset.lineEnd = String(line.line_end);
    row.append(makeEl("span", "log-ln", String(line.line_start)), makeEl("span", "log-kind", line.kind), makeEl("span", "", line.raw_text));
    frag.appendChild(row);
  }
  el.rawLogViewer.appendChild(frag);
}

function applySearchFilter() {
  if (!state.payload) return;
  const q = state.searchQuery.trim().toLowerCase();
  let logHits = 0;
  el.rawLogViewer.querySelectorAll(".log-row").forEach((row) => {
    const hit = Boolean(q && row.textContent.toLowerCase().includes(q));
    row.classList.toggle("search-hit", hit);
    if (hit) logHits += 1;
  });
  el.logMatchInfo.textContent = q ? `${logHits} hit${logHits === 1 ? "" : "s"}` : "";
}

function highlightSelectedStep() {
  if (!state.payload) return;
  const step = state.payload.lesson.steps.find((s) => s.step_id === state.selectedStepId);
  el.stepsContainer.querySelectorAll(".step-card").forEach((c) => {
    c.classList.toggle("selected", c.dataset.stepId === state.selectedStepId);
  });

  state.defectHandles.clear();
  state.highlightedHandles = new Set(state.payload.step_handles[state.selectedStepId] || []);
  state.ambiguousHandles = new Set(state.payload.candidate_handles?.[state.selectedStepId] || []);
  const tlSteps = getTimelineSteps();
  const revealed = new Set();
  const useCumulative = state.timelineActive && state.timelineIndex >= 0 && tlSteps.length > 0;
  if (useCumulative) {
    for (let i = 0; i <= Math.min(state.timelineIndex, tlSteps.length - 1); i += 1) {
      for (const h of (state.payload.step_handles[tlSteps[i].step_id] || [])) revealed.add(h);
    }
  }
  el.svgStage.querySelectorAll(".cad-entity").forEach((node) => {
    const h = node.getAttribute("data-handle");
    const isHit = Boolean(h && state.highlightedHandles.has(h));
    const isCand = Boolean(h && state.ambiguousHandles.has(h));
    node.classList.toggle("is-highlighted", isHit);
    node.classList.toggle("is-ambiguous", isCand);
    node.classList.toggle("is-defect", false);
    node.classList.toggle("is-dimmed", useCumulative && !isHit && !isCand && (!h || !revealed.has(h)));
  });

  if (step) {
    if (state.highlightedHandles.size) {
      el.svgHover.textContent = `${step.step_id} (${step.command}) · handles ${Array.from(state.highlightedHandles).join(", ")}`;
    } else if (state.ambiguousHandles.size) {
      el.svgHover.textContent = `${step.step_id} (${step.command}) · ambiguous candidates ${Array.from(state.ambiguousHandles).join(", ")}`;
    } else {
      el.svgHover.textContent = `${step.step_id} (${step.command}) · no matched handle (${step.match_status || "unverified"})`;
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
  if (firstMatch) firstMatch.scrollIntoView({ block: "center", behavior: "auto" });
  renderComparePanel();
}

function getTimelineSteps() {
  if (!state.payload) return [];
  return [...state.payload.lesson.steps]
    .filter((s) => state.timelineIncludeFiltered || (s.visible && s.lifecycle === "active"))
    .sort((a, b) => a.display_order - b.display_order);
}

function syncTimelineToSelection() {
  const idx = getTimelineSteps().findIndex((s) => s.step_id === state.selectedStepId);
  if (idx >= 0) state.timelineIndex = idx;
  renderTimelineBar();
}

function renderTimelineBar() {
  if (state.mode === "log" && state.payload) {
    el.timelineBar.classList.remove("hidden");
    el.tlToggleWrap.classList.remove("hidden");
    const steps = getTimelineSteps();
    el.tlScrubber.max = String(Math.max(0, steps.length - 1));
    if (state.timelineIndex >= steps.length) state.timelineIndex = steps.length - 1;
    if (state.timelineIndex < 0 && steps.length) {
      const idx = steps.findIndex((s) => s.step_id === state.selectedStepId);
      state.timelineIndex = idx >= 0 ? idx : 0;
    }
    el.tlScrubber.value = String(Math.max(0, state.timelineIndex));
    el.tlStatus.textContent = steps.length ? `${state.timelineIndex + 1} / ${steps.length}` : "0 / 0";
    const cur = steps[state.timelineIndex];
    el.tlNote.textContent = cur && MODIFY_CMDS.has(cur.command)
      ? `${cur.command}: intermediate geometry unavailable from final DXF`
      : (cur ? `${cur.command} (${cur.match_status || cur.epistemic})` : "");
    return;
  }
  if (state.mode === "trace" && state.tracePayload) {
    el.timelineBar.classList.remove("hidden");
    el.tlToggleWrap.classList.add("hidden");
    const max = state.tracePayload.max_seq ?? 0;
    const cur = state.traceAtSeq !== null ? state.traceAtSeq : max;
    el.tlScrubber.max = String(max);
    el.tlScrubber.value = String(cur);
    el.tlStatus.textContent = `seq ${cur} / ${max}`;
    el.tlNote.textContent = `${Object.keys(state.tracePayload.timeline.entities || {}).length} entities replayed`;
    return;
  }
  el.timelineBar.classList.add("hidden");
}

function setTimelineStep(idx) {
  if (state.mode === "trace" && state.tracePayload) {
    const clamped = Math.min(state.tracePayload.max_seq ?? 0, Math.max(0, idx));
    return loadTrace(state.tracePayload.trace_path, clamped, { includeEvents: false });
  }
  const steps = getTimelineSteps();
  if (!steps.length) return;
  state.timelineActive = true;
  state.timelineIndex = Math.min(steps.length - 1, Math.max(0, idx));
  const cur = steps[state.timelineIndex];
  state.selectedStepId = cur.step_id;
  renderTimelineBar();
  highlightSelectedStep();
  const card = el.stepsContainer.querySelector(`.step-card[data-step-id="${cur.step_id}"]`);
  if (card) card.scrollIntoView({ block: "nearest", behavior: "auto" });
}

function stopPlayback() {
  state.playing = false;
  clearTimeout(state.playTimer);
  clearInterval(state.playTimer);
  state.playTimer = null;
  el.btnTlPlay.textContent = "Play";
}

function togglePlay() {
  if (state.playing) { stopPlayback(); return; }
  state.playing = true;
  el.btnTlPlay.textContent = "Pause";
  const intervalMs = Math.max(250, Math.round(900 / state.playSpeed));
  if (state.mode === "trace" && state.tracePayload) {
    const tickTrace = async () => {
      if (!state.playing || state.mode !== "trace" || !state.tracePayload) return;
      const max = state.tracePayload.max_seq ?? 0;
      const cur = state.traceAtSeq ?? max;
      if (cur >= max) { stopPlayback(); return; }
      const ok = await loadTrace(state.tracePayload.trace_path, cur + 1, { includeEvents: false });
      if (!ok || !state.playing) {
        if (!ok) stopPlayback();
        return;
      }
      const nextMax = state.tracePayload?.max_seq ?? max;
      if ((state.traceAtSeq ?? nextMax) >= nextMax) { stopPlayback(); return; }
      state.playTimer = setTimeout(tickTrace, intervalMs);
    };
    state.playTimer = setTimeout(tickTrace, intervalMs);
    return;
  }
  state.playTimer = setInterval(() => {
    const list = getTimelineSteps();
    if (!list.length || state.timelineIndex >= list.length - 1) { stopPlayback(); return; }
    setTimelineStep(state.timelineIndex + 1);
  }, intervalMs);
}

function renderComparePanel() {
  const panel = el.comparePanel;
  panel.innerHTML = "";
  const step = state.mode === "log" ? state.payload?.lesson?.steps.find((s) => s.step_id === state.selectedStepId) : null;
  const showForModify = Boolean(step && MODIFY_CMDS.has(step.command));
  if (!showForModify && !state.checkpointDiff) {
    panel.classList.add("hidden");
    return;
  }
  panel.classList.remove("hidden");
  if (state.checkpointDiff) {
    const d = state.checkpointDiff;
    const row = makeEl("div", "inline-actions");
    row.style.marginTop = "0";
    row.appendChild(makeEl("span", "", `Diff: +${d.added.length} added · -${d.removed.length} removed · ~${d.modified.length} modified · ${d.unchanged_count} unchanged`));
    const btnClear = makeEl("button", "btn-xs", "Clear");
    btnClear.type = "button";
    btnClear.addEventListener("click", () => { state.checkpointDiff = null; renderComparePanel(); });
    row.appendChild(btnClear);
    panel.appendChild(row);
    return;
  }
  const btnPick = makeEl("button", "btn-xs", "Diff before.dxf vs after.dxf");
  btnPick.type = "button";
  btnPick.addEventListener("click", runCheckpointDiff);
  panel.append(
    makeEl("div", "", `Before/after (${step.command}): ${step.match_explanation || "Selection handles absent from LOGFILEON."}`),
    btnPick
  );
}

async function runCheckpointDiff() {
  try {
    const beforePath = await invoke("pick_file_cmd", { kind: "dxf" });
    if (!beforePath) return;
    const afterPath = await invoke("pick_file_cmd", { kind: "dxf" });
    if (!afterPath) return;
    state.checkpointDiff = await invoke("diff_dxf_pair_cmd", { beforePath, afterPath });
    renderComparePanel();
    setStatus(`Checkpoint diff ready: +${state.checkpointDiff.added.length} / -${state.checkpointDiff.removed.length} / ~${state.checkpointDiff.modified.length}`, "ok");
  } catch (err) {
    setStatus(`DXF diff failed: ${err}`, "error");
  }
}

let exportReqId = 0;

async function refreshExports() {
  const req = buildRenderRequest();
  if (!req) return;
  const reqId = ++exportReqId;
  try {
    const rendered = await invoke("render_exports_cmd", { request: req });
    if (reqId !== exportReqId) return;
    state.lastExports = rendered;
    el.htmlPreviewFrame.srcdoc = rendered.html;
    el.mdPreviewPre.textContent = rendered.markdown;
  } catch (err) {
    if (reqId !== exportReqId) return;
    setStatus(`Preview render failed: ${err}`, "error");
  }
}

function scheduleExportRefresh() {
  clearTimeout(state.previewTimer);
  state.previewTimer = setTimeout(() => { refreshExports(); }, 180);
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
      const ov = tpl.section_title_overrides?.[sec.section_id];
      if (ov) { sec.title = ov; state.manualEdits.sectionTitles.set(sec.section_id, ov); }
    }
    state.templateSnippets = Array.isArray(tpl.annotation_snippets) ? tpl.annotation_snippets : [];
    state.showEpistemicBadges = Boolean(tpl.default_show_badges ?? true);
    state.includeAppendix = Boolean(tpl.default_include_appendix ?? true);
    el.chkBadges.checked = state.showEpistemicBadges;
    el.chkAppendix.checked = state.includeAppendix;
    setDirty(true);
    renderEditor();
    scheduleExportRefresh();
    setStatus(`Applied template "${tpl.name}"`, "ok");
  } catch (err) {
    setStatus(`Apply template failed: ${err}`, "error");
  }
}

async function saveTemplateFile() {
  if (!state.payload) return;
  const lesson = state.payload.lesson;
  const overrides = {};
  for (const sec of lesson.sections) overrides[sec.section_id] = sec.title;
  try {
    const saved = await invoke("save_template_cmd", {
      template: {
        schema: "cadl.docgen.template",
        schema_version: "1.0.0",
        name: lesson.title || "CADLearn Template",
        default_subtitle: lesson.subtitle || null,
        section_title_overrides: overrides,
        annotation_snippets: state.templateSnippets,
        default_show_badges: state.showEpistemicBadges,
        default_include_appendix: state.includeAppendix,
      },
      suggestedName: "cadlearn-lesson",
    });
    if (saved) setStatus(`Saved template ${saved}`, "ok");
  } catch (err) {
    setStatus(`Save template failed: ${err}`, "error");
  }
}

async function runExportDialog(format) {
  const req = buildRenderRequest();
  if (!req) return;
  const slug = (req.lesson.title || "cadl-lesson").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "cadl-lesson";
  try {
    const savedPath = await invoke("export_with_dialog_cmd", {
      request: { format, suggested_name: slug, render: req },
    });
    if (savedPath) {
      if (format === "lesson_json") {
        if (state.mode === "plan") setPlanDirty(false);
        else { setDirty(false); if (state.prefs) state.prefs.last_lesson_path = savedPath; }
        persistPrefs();
      }
      setStatus(`Saved ${savedPath}`, "ok");
    }
  } catch (err) {
    setStatus(`Export failed: ${err}`, "error");
  }
}

async function triggerPrintPdf() {
  if (!buildRenderRequest()) return;
  await refreshExports();
  if (!state.lastExports?.html) return;
  document.getElementById("print-iframe")?.remove();
  const frame = document.createElement("iframe");
  frame.id = "print-iframe";
  frame.title = "Print lesson";
  frame.setAttribute("sandbox", "allow-modals");
  frame.setAttribute("aria-hidden", "true");
  frame.style.cssText = "position:fixed;right:0;bottom:0;width:0;height:0;border:0;visibility:hidden;";
  const cleanup = () => {
    if (frame.isConnected) frame.remove();
  };
  frame.addEventListener("load", () => {
    try {
      frame.contentWindow?.addEventListener("afterprint", cleanup, { once: true });
    } catch {
      // Opaque sandboxed iframe may block event listeners; timed cleanup handles removal.
    }
    try {
      frame.contentWindow?.focus();
      frame.contentWindow?.print();
    } catch (err) {
      cleanup();
      setStatus(`Print failed: ${err}`, "error");
    }
    setTimeout(cleanup, 60000);
  }, { once: true });
  frame.srcdoc = state.lastExports.html;
  document.body.appendChild(frame);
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
  let active = false, startX = 0, startW = 0;
  const getPaneWidth = (which) => parseInt(
    getComputedStyle(document.documentElement).getPropertyValue(which === "left" ? "--pane-left-w" : "--pane-right-w"),
    10
  ) || (which === "left" ? 256 : 448);
  handle.addEventListener("pointerdown", (e) => {
    active = true; startX = e.clientX; startW = getPaneWidth(side);
    handle.classList.add("dragging"); handle.setPointerCapture(e.pointerId);
  });
  handle.addEventListener("pointermove", (e) => {
    if (!active) return;
    const next = side === "left" ? startW + (e.clientX - startX) : startW - (e.clientX - startX);
    applyPaneWidths(side === "left" ? next : getPaneWidth("left"), side === "right" ? next : getPaneWidth("right"));
  });
  const finish = () => { if (!active) return; active = false; handle.classList.remove("dragging"); persistPrefs(); };
  handle.addEventListener("pointerup", finish);
  handle.addEventListener("pointercancel", finish);
}

function wireEvents() {
  // Mode nav
  document.querySelectorAll(".nav-item").forEach((btn) => {
    btn.addEventListener("click", () => switchMode(btn.dataset.mode));
  });

  // Plan empty buttons
  document.getElementById("btn-plan-empty-sample").addEventListener("click", () => loadSamplePlan("s01"));
  document.getElementById("btn-plan-empty-dxf").addEventListener("click", handlePickPlanDxf);
  document.getElementById("btn-plan-empty-f3").addEventListener("click", () => loadSamplePlan("f3"));
  el.inpPlanTitle.addEventListener("input", () => {
    if (!state.planPayload) return;
    state.planPayload.lesson.title = el.inpPlanTitle.value;
    setPlanDirty(true); scheduleExportRefresh();
  });
  el.inpPlanSubtitle.addEventListener("input", () => {
    if (!state.planPayload) return;
    const v = el.inpPlanSubtitle.value.trim();
    state.planPayload.lesson.subtitle = v ? el.inpPlanSubtitle.value : null;
    setPlanDirty(true); scheduleExportRefresh();
  });

  // Log empty & controls
  document.getElementById("btn-empty-sample").addEventListener("click", loadSampleSession);
  document.getElementById("btn-empty-log").addEventListener("click", () => handlePickFile("log"));
  document.getElementById("btn-empty-json").addEventListener("click", () => handlePickFile("lesson_json"));
  el.btnRestoreRecent.addEventListener("click", () => {
    if (state.prefs?.last_log_path) loadSession(state.prefs.last_log_path, state.prefs.last_dxf_path || null, false);
  });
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
  const syncBadgeCheck = (checked) => {
    state.showEpistemicBadges = checked;
    el.chkBadges.checked = checked;
    el.chkPlanBadges.checked = checked;
    persistPrefs();
    scheduleExportRefresh();
  };
  const syncAppendixCheck = (checked) => {
    state.includeAppendix = checked;
    el.chkAppendix.checked = checked;
    el.chkPlanAppendix.checked = checked;
    persistPrefs();
    scheduleExportRefresh();
  };
  el.chkBadges.addEventListener("change", () => syncBadgeCheck(el.chkBadges.checked));
  el.chkPlanBadges.addEventListener("change", () => syncBadgeCheck(el.chkPlanBadges.checked));
  el.chkAppendix.addEventListener("change", () => syncAppendixCheck(el.chkAppendix.checked));
  el.chkPlanAppendix.addEventListener("change", () => syncAppendixCheck(el.chkPlanAppendix.checked));
  el.inpTitle.addEventListener("input", () => {
    if (!state.payload) return;
    state.payload.lesson.title = el.inpTitle.value;
    state.manualEdits.title = el.inpTitle.value;
    setDirty(true); scheduleExportRefresh();
  });
  el.inpSubtitle.addEventListener("input", () => {
    if (!state.payload) return;
    const v = el.inpSubtitle.value.trim();
    const val = v ? el.inpSubtitle.value : null;
    state.payload.lesson.subtitle = val;
    state.manualEdits.subtitle = val;
    setDirty(true); scheduleExportRefresh();
  });
  let searchTimer = null;
  el.inpSearch.addEventListener("input", () => {
    state.searchQuery = el.inpSearch.value;
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => {
      searchTimer = null;
      renderEditor();
      highlightSelectedStep();
      applySearchFilter();
    }, 120);
  });
  el.btnApplyTemplate.addEventListener("click", applyTemplateFile);
  el.btnSaveTemplate.addEventListener("click", saveTemplateFile);

  // KB buttons & subtabs
  document.getElementById("btn-kb-empty-open").addEventListener("click", handlePickKbOpen);
  document.getElementById("btn-kb-empty-build").addEventListener("click", handleBuildKbFromFolder);
  document.querySelectorAll(".subtab").forEach((st) => {
    st.addEventListener("click", () => {
      state.kbTab = st.dataset.kbtab;
      document.querySelectorAll(".subtab").forEach((b) => b.classList.toggle("active", b === st));
      document.querySelectorAll(".subpanel").forEach((p) => p.classList.toggle("hidden", p.id !== `kb-panel-${state.kbTab}`));
    });
  });

  // Trace empty
  document.getElementById("btn-trace-empty-open").addEventListener("click", handlePickTrace);

  // Bridge
  document.getElementById("btn-bridge-pick-accore").addEventListener("click", async () => {
    const p = await invoke("pick_file_cmd", { kind: "exe" }).catch(() => null);
    if (p) el.inpBridgeAccore.value = p;
  });
  document.getElementById("btn-bridge-pick-dll").addEventListener("click", async () => {
    const p = await invoke("pick_file_cmd", { kind: "dll" }).catch(() => null);
    if (p) el.inpBridgeDll.value = p;
  });
  document.getElementById("btn-bridge-qualify").addEventListener("click", runBridgeQualification);
  document.getElementById("btn-bridge-extract").addEventListener("click", runBridgeExtractScene);
  document.getElementById("btn-eval-student").addEventListener("click", runStudentEvaluation);
  document.getElementById("btn-copy-mcp").addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(el.mcpCmdText.textContent || "");
      setStatus("Copied cadl-mcp command", "ok");
    } catch {
      setStatus("Clipboard copy unavailable", "error");
    }
  });

  // Exports & panel toggles
  el.btnExportMd.addEventListener("click", () => runExportDialog("markdown"));
  el.btnExportHtml.addEventListener("click", () => runExportDialog("html"));
  el.btnExportJson.addEventListener("click", () => runExportDialog("lesson_json"));
  el.btnPrintPdf.addEventListener("click", triggerPrintPdf);
  el.btnToggleLeft.addEventListener("click", () => { state.leftCollapsed = !state.leftCollapsed; applyPaneLayout(); persistPrefs(); });
  el.btnToggleRight.addEventListener("click", () => { state.rightCollapsed = !state.rightCollapsed; applyPaneLayout(); persistPrefs(); });

  // Right inspector tabs
  document.querySelectorAll(".tab").forEach((tab) => {
    tab.addEventListener("click", () => activateRightTab(tab.dataset.tab));
  });
  el.btnAnaRelations.addEventListener("click", () => { state.analysisTab = "relations"; syncAnalysisTabs(); renderAnalysisPanel(); });
  el.btnAnaDefects.addEventListener("click", () => { state.analysisTab = "defects"; syncAnalysisTabs(); renderAnalysisPanel(); });

  const btnPrevHtml = document.getElementById("btn-prev-html");
  const btnPrevMd = document.getElementById("btn-prev-md");
  btnPrevHtml.addEventListener("click", () => {
    btnPrevHtml.classList.add("active"); btnPrevMd.classList.remove("active");
    el.htmlPreviewFrame.classList.remove("hidden"); el.mdPreviewPre.classList.add("hidden");
  });
  btnPrevMd.addEventListener("click", () => {
    btnPrevMd.classList.add("active"); btnPrevHtml.classList.remove("active");
    el.mdPreviewPre.classList.remove("hidden"); el.htmlPreviewFrame.classList.add("hidden");
  });

  // SVG zoom controls
  document.getElementById("btn-zoom-in").addEventListener("click", () => zoomSvgAround(0.8));
  document.getElementById("btn-zoom-out").addEventListener("click", () => zoomSvgAround(1.25));
  document.getElementById("btn-zoom-fit").addEventListener("click", fitSvgAll);
  el.btnZoomSel.addEventListener("click", fitSvgSelected);
  el.btnCompareDxf.addEventListener("click", runCheckpointDiff);

  // Timeline
  el.btnTlPrev.addEventListener("click", () => {
    stopPlayback();
    const cur = state.mode === "trace" ? (state.traceAtSeq ?? state.tracePayload?.max_seq ?? 0) : state.timelineIndex;
    setTimelineStep(cur - 1);
  });
  el.btnTlNext.addEventListener("click", () => {
    stopPlayback();
    const cur = state.mode === "trace" ? (state.traceAtSeq ?? state.tracePayload?.max_seq ?? 0) : state.timelineIndex;
    setTimelineStep(cur + 1);
  });
  el.btnTlPlay.addEventListener("click", togglePlay);
  el.selTlSpeed.addEventListener("change", () => {
    state.playSpeed = Number(el.selTlSpeed.value) || 1;
    if (state.playing) { stopPlayback(); togglePlay(); }
  });
  let scrubTimer = null;
  el.tlScrubber.addEventListener("input", () => {
    stopPlayback();
    const val = Number(el.tlScrubber.value) || 0;
    if (state.mode === "trace" && state.tracePayload) {
      clearTimeout(scrubTimer);
      const max = state.tracePayload.max_seq ?? 0;
      el.tlStatus.textContent = `seq ${Math.min(max, Math.max(0, val))} / ${max}`;
      scrubTimer = setTimeout(() => {
        scrubTimer = null;
        setTimelineStep(val);
      }, 120);
    } else {
      setTimelineStep(val);
    }
  });
  el.tlScrubber.addEventListener("change", () => {
    if (scrubTimer) {
      clearTimeout(scrubTimer);
      scrubTimer = null;
      setTimelineStep(Number(el.tlScrubber.value) || 0);
    }
  });
  el.chkTlFiltered.addEventListener("change", () => {
    stopPlayback(); state.timelineIncludeFiltered = el.chkTlFiltered.checked;
    state.timelineIndex = 0; renderTimelineBar(); highlightSelectedStep();
  });

  wireSplitter(el.splitterLeft, "left");
  wireSplitter(el.splitterRight, "right");

  // Keyboard shortcuts
  window.addEventListener("keydown", (e) => {
    const typing = Boolean(e.target.closest("input, textarea, select"));
    if (e.ctrlKey || e.metaKey) {
      const k = e.key.toLowerCase();
      if (k === "[") { e.preventDefault(); state.leftCollapsed = !state.leftCollapsed; applyPaneLayout(); persistPrefs(); }
      else if (k === "]") { e.preventDefault(); state.rightCollapsed = !state.rightCollapsed; applyPaneLayout(); persistPrefs(); }
      else if (k === "o") {
        e.preventDefault();
        if (state.mode === "plan") handlePickPlanDxf();
        else if (state.mode === "kb") handlePickKbOpen();
        else if (state.mode === "trace") handlePickTrace();
        else handlePickFile("log");
      } else if (k === "s" && buildRenderRequest()) { e.preventDefault(); runExportDialog("lesson_json"); }
      else if (k === "p" && buildRenderRequest()) { e.preventDefault(); triggerPrintPdf(); }
      else if (k === "f" && state.mode === "log" && state.payload) { e.preventDefault(); el.inpSearch.focus(); el.inpSearch.select(); }
      return;
    }
    if (!typing && state.mode === "log" && state.payload && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      const cards = Array.from(el.stepsContainer.querySelectorAll(".step-card"));
      if (!cards.length) return;
      const curIdx = cards.findIndex((c) => c.dataset.stepId === state.selectedStepId);
      const nextIdx = e.key === "ArrowDown" ? Math.min(cards.length - 1, curIdx + 1) : Math.max(0, curIdx - 1);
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

  if (tauriWindow?.getCurrentWindow) {
    const win = tauriWindow.getCurrentWindow();
    let closeConfirmOpen = false;
    win.onCloseRequested(async (event) => {
      if (!(state.dirty || state.planDirty)) return;
      event.preventDefault();
      if (closeConfirmOpen) return;
      closeConfirmOpen = true;
      try {
        if (await confirmDiscardIfDirty("closing CADLearn", true)) {
          setDirty(false); setPlanDirty(false);
          await win.destroy();
        }
      } finally {
        closeConfirmOpen = false;
      }
    }).catch(() => {});
  }

  // Native drag-and-drop across all modes
  if (tauriEvent?.listen) {
    tauriEvent.listen("tauri://drag-enter", () => {
      el.dropzone.classList.add("drag-over");
      el.dropzonePlan.classList.add("drag-over");
    });
    tauriEvent.listen("tauri://drag-leave", () => {
      el.dropzone.classList.remove("drag-over");
      el.dropzonePlan.classList.remove("drag-over");
    });
    tauriEvent.listen("tauri://drag-drop", (event) => {
      el.dropzone.classList.remove("drag-over");
      el.dropzonePlan.classList.remove("drag-over");
      const paths = event.payload?.paths || [];
      let log = null, dxf = null, json = null, jsonl = null;
      for (const p of paths) {
        const lower = String(p).toLowerCase();
        if (lower.endsWith(".log") || lower.endsWith(".txt")) log = p;
        else if (lower.endsWith(".dxf")) dxf = p;
        else if (lower.endsWith(".jsonl")) jsonl = p;
        else if (lower.endsWith(".json")) json = p;
      }
      if (jsonl) { switchMode("trace"); loadTrace(jsonl, null, { includeEvents: true }); return; }
      if (dxf && !log && state.mode === "plan") {
        loadPlanSession(dxf, json || state.planPayload?.kb_path || null);
        return;
      }
      if (json && !log && state.mode === "kb") {
        invoke("load_kb_cmd", { path: json }).then((kb) => { state.kb = kb; state.kbPath = json; renderTopbarModeActions(); renderKbView(); }).catch((e) => setStatus(`Open KB failed: ${e}`, "error"));
        return;
      }
      if (json && !log) { openLessonJson(json); return; }
      const nextLog = log || state.payload?.log_path;
      const nextDxf = dxf || (log ? null : state.payload?.dxf_path);
      if (nextLog) { switchMode("log"); loadSession(nextLog, nextDxf, !log); }
      else if (dxf) { switchMode("plan"); loadPlanSession(dxf, null); }
      else setStatus("Drop a .dxf, .log, .jsonl, or .json file", "error");
    });
  }
}

renderTopbarModeActions();
wireEvents();
initPrefs();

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
    el.chkDefaultFilter.checked = state.useDefaultFilter;
    el.chkBadges.checked = state.showEpistemicBadges;
    el.chkAppendix.checked = state.includeAppendix;
    applyPaneWidths(prefs.pane_left_w, prefs.pane_right_w);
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
    if (!preserveEdits) state.svgZoom = 1.0;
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
  el.editorEmpty.classList.toggle("hidden", hasSession);
  el.editorContent.classList.toggle("hidden", !hasSession);
  if (!hasSession) return;

  renderMetadata();
  renderFilterChips();
  renderGaps();
  renderEditor();
  renderSvg();
  renderRawLog();
  highlightSelectedStep();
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
  el.metaVerified.textContent = lesson.autocad_verified
    ? "AutoCAD 2027 verified"
    : "Unverified";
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
    if (ev.target.closest("button, textarea, input")) return;
    state.selectedStepId = step.step_id;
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
  src.textContent = `${step.step_id} · lines ${step.line_start}–${step.line_end}`;
  card.appendChild(src);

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

  footer.append(note, btnAttach);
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
  if (!scene_svg) {
    el.svgInfo.textContent = "No DXF attached";
    el.svgStage.innerHTML = '<div class="muted center-msg">Attach an ASCII .DXF file to preview verified geometry</div>';
    return;
  }
  el.svgInfo.textContent = `${scene.entities.length} entities · ${scene.layers.length} layers`;
  const wrap = document.createElement("div");
  wrap.className = "svg-zoom-wrap";
  wrap.style.transform = `scale(${state.svgZoom})`;
  wrap.innerHTML = scene_svg;

  wrap.querySelectorAll(".cad-entity").forEach((node) => {
    node.addEventListener("mouseenter", () => {
      const t = node.getAttribute("data-entity-type") || "";
      const h = node.getAttribute("data-handle") || "none";
      const l = node.getAttribute("data-layer") || "";
      el.svgHover.textContent = `${t} · handle ${h} · layer ${l}`;
    });
  });
  el.svgStage.appendChild(wrap);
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
  el.svgStage.querySelectorAll(".cad-entity").forEach((node) => {
    const h = node.getAttribute("data-handle");
    node.classList.toggle("is-highlighted", Boolean(h && handles.has(h)));
  });
  if (step) {
    el.svgHover.textContent = handles.size
      ? `${step.step_id} (${step.command}) · handles ${Array.from(handles).join(", ")}`
      : `${step.step_id} (${step.command}) · no matched DXF handle`;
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

  // SVG zoom controls
  const applyZoom = (next) => {
    state.svgZoom = Math.min(3.0, Math.max(0.5, next));
    const wrap = el.svgStage.querySelector(".svg-zoom-wrap");
    if (wrap) wrap.style.transform = `scale(${state.svgZoom})`;
  };
  document.getElementById("btn-zoom-in").addEventListener("click", () => applyZoom(state.svgZoom + 0.25));
  document.getElementById("btn-zoom-out").addEventListener("click", () => applyZoom(state.svgZoom - 0.25));
  document.getElementById("btn-zoom-fit").addEventListener("click", () => applyZoom(1.0));

  // Resizable splitters
  wireSplitter(el.splitterLeft, "left");
  wireSplitter(el.splitterRight, "right");

  // Keyboard shortcuts
  window.addEventListener("keydown", (e) => {
    const typing = Boolean(e.target.closest("input, textarea, select"));
    if (e.ctrlKey || e.metaKey) {
      const k = e.key.toLowerCase();
      if (k === "o") {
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

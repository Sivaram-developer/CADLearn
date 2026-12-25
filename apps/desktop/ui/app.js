// CADLearn Desktop Studio — zero-build vanilla ES module controller.
// Communicates solely with in-process Rust Tauri 2 commands via window.__TAURI__.

const tauriCore = window.__TAURI__?.core;
const tauriEvent = window.__TAURI__?.event;

const state = {
  payload: null,            // DesktopSessionPayload from Rust
  selectedStepId: null,     // Currently inspected step_id
  useDefaultFilter: true,
  allowWin1252: false,
  excludeCommands: new Set(),
  includeCommands: new Set(),
  showHiddenInEditor: true,
  showEpistemicBadges: true,
  includeAppendix: true,
  previewMode: "html",      // "html" | "md"
  svgZoom: 1.0,
  lastExports: null,
  previewTimer: null,
};

const el = {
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
  inpTitle: document.getElementById("inp-title"),
  inpSubtitle: document.getElementById("inp-subtitle"),
  stepsContainer: document.getElementById("steps-container"),
  svgInfo: document.getElementById("svg-info"),
  svgStage: document.getElementById("svg-stage"),
  svgHover: document.getElementById("svg-hover"),
  logInfo: document.getElementById("log-info"),
  rawLogViewer: document.getElementById("raw-log-viewer"),
  htmlPreviewFrame: document.getElementById("html-preview-frame"),
  mdPreviewPre: document.getElementById("md-preview-pre"),
  printSheet: document.getElementById("print-sheet"),
  btnExportMd: document.getElementById("btn-export-md"),
  btnExportHtml: document.getElementById("btn-export-html"),
  btnExportJson: document.getElementById("btn-export-json"),
  btnPrintPdf: document.getElementById("btn-print-pdf"),
};

function setStatus(message, tone = "") {
  el.statusBar.textContent = message;
  el.statusBar.className = tone ? `status-bar ${tone}` : "status-bar";
}

async function invoke(cmd, args = {}) {
  if (!tauriCore?.invoke) {
    throw new Error("Tauri runtime unavailable. Launch this UI via `cargo run --manifest-path apps/desktop/src-tauri/Cargo.toml`.");
  }
  return tauriCore.invoke(cmd, args);
}

function captureInstructorEdits() {
  if (!state.payload?.lesson) return null;
  const notes = new Map();
  for (const s of state.payload.lesson.steps) {
    if (s.instructor_note) notes.set(s.step_id, s.instructor_note);
  }
  return {
    title: state.payload.lesson.title,
    subtitle: state.payload.lesson.subtitle,
    notes,
  };
}

function reapplyInstructorEdits(saved) {
  if (!saved || !state.payload?.lesson) return;
  state.payload.lesson.title = saved.title;
  state.payload.lesson.subtitle = saved.subtitle;
  for (const step of state.payload.lesson.steps) {
    if (saved.notes.has(step.step_id)) {
      step.instructor_note = saved.notes.get(step.step_id);
    }
  }
}

async function loadSession(logPath, dxfPath, preserveEdits = false) {
  const saved = preserveEdits ? captureInstructorEdits() : null;
  setStatus(`Loading session: ${logPath}...`);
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
    state.payload = payload;
    reapplyInstructorEdits(saved);
    const firstActive = payload.lesson.steps.find((s) => s.visible) || payload.lesson.steps[0];
    state.selectedStepId = firstActive ? firstActive.step_id : null;
    state.svgZoom = 1.0;
    renderAll();
    await refreshExports();
    setStatus(
      `Loaded ${payload.lesson.steps.length} steps` +
        (payload.scene ? ` · ${payload.scene.entities.length} DXF entities correlated` : " · command-log only"),
      "ok"
    );
  } catch (err) {
    setStatus(`Load failed: ${err}`, "error");
  }
}

async function loadSampleSession() {
  setStatus("Loading bundled AutoCAD 2027 s01 sample...");
  try {
    const payload = await invoke("load_sample_session_cmd");
    state.payload = payload;
    state.useDefaultFilter = true;
    state.excludeCommands.clear();
    state.includeCommands.clear();
    el.chkDefaultFilter.checked = true;
    const firstActive = payload.lesson.steps.find((s) => s.visible) || payload.lesson.steps[0];
    state.selectedStepId = firstActive ? firstActive.step_id : null;
    state.svgZoom = 1.0;
    renderAll();
    await refreshExports();
    setStatus(
      `Loaded real AutoCAD 2027 sample (${payload.lesson.steps.length} steps, ${payload.scene?.entities.length ?? 0} DXF entities).`,
      "ok"
    );
  } catch (err) {
    setStatus(`Sample load failed: ${err}`, "error");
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
}

function renderMetadata() {
  const { lesson, scene } = state.payload;
  if (lesson.source_log) {
    el.metaLog.textContent = `${lesson.source_log.file_name} (${lesson.source_log.byte_len} B · ${lesson.source_log.sha256.slice(0, 10)}…)`;
  } else {
    el.metaLog.textContent = state.payload.log_path;
  }
  if (lesson.source_dxf) {
    el.metaDxf.textContent = `${lesson.source_dxf.file_name} (${lesson.source_dxf.byte_len} B)`;
  } else {
    el.metaDxf.textContent = "None attached";
  }
  if (!scene) {
    el.metaUnits.textContent = "Not provided";
  } else if (scene.units.status === "known") {
    el.metaUnits.textContent = `${scene.units.unit_name} ($INSUNITS=${scene.units.insunits_code})`;
  } else if (scene.units.status === "conflicting") {
    el.metaUnits.textContent = `Conflicting ($INSUNITS=${scene.units.insunits_code})`;
  } else {
    el.metaUnits.textContent = "Unknown";
  }
  el.metaCorr.textContent =
    lesson.geometry_correlation_status === "correlated" ? "Correlated with DXF" : "Command-log only";
  el.metaVerified.textContent = lesson.autocad_verified
    ? "Verified (AutoCAD 2027 R26.0)"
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
  const cmds = state.payload.observed_commands;
  if (!cmds.length) {
    el.cmdChips.textContent = "No commands parsed.";
    return;
  }
  for (const cmd of cmds) {
    const filtered = isCommandFiltered(cmd);
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = filtered ? "cmd-chip filtered" : "cmd-chip";
    btn.textContent = cmd;
    btn.title = filtered ? `Click to include ${cmd}` : `Click to filter out ${cmd}`;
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
    li.textContent = "No gaps or unknowns reported.";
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

function renderEditor() {
  const lesson = state.payload.lesson;
  el.inpTitle.value = lesson.title;
  el.inpSubtitle.value = lesson.subtitle ?? "";
  el.stepsContainer.innerHTML = "";

  const stepMap = new Map(lesson.steps.map((s) => [s.step_id, s]));
  const rendered = new Set();

  // Order sections by their earliest step's display_order
  const sections = lesson.sections
    .map((sec, idx) => {
      const steps = sec.step_ids
        .map((id) => stepMap.get(id))
        .filter((s) => s && (state.showHiddenInEditor || s.visible))
        .sort((a, b) => a.display_order - b.display_order);
      return { sec, idx, steps };
    })
    .filter((g) => g.steps.length > 0)
    .sort((a, b) => a.steps[0].display_order - b.steps[0].display_order || a.idx - b.idx);

  let visibleCounter = 0;

  const appendSection = (heading, epistemic, steps) => {
    const secEl = document.createElement("div");
    secEl.className = "section-block";

    const h = document.createElement("h3");
    h.className = "section-heading";
    h.textContent = heading;
    if (epistemic) h.appendChild(makeBadge(epistemic));
    secEl.appendChild(h);

    for (const step of steps) {
      rendered.add(step.step_id);
      if (step.visible) visibleCounter += 1;
      secEl.appendChild(renderStepCard(step, step.visible ? visibleCounter : null));
    }
    el.stepsContainer.appendChild(secEl);
  };

  sections.forEach((g, i) => {
    appendSection(`${i + 1}. ${g.sec.title}`, g.sec.epistemic, g.steps);
  });

  const remaining = lesson.steps
    .filter((s) => !rendered.has(s.step_id) && (state.showHiddenInEditor || s.visible))
    .sort((a, b) => a.display_order - b.display_order);
  if (remaining.length) {
    appendSection("Unassigned / Non-Active Commands", null, remaining);
  }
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
  src.textContent = `${step.step_id} · log lines ${step.line_start}–${step.line_end}`;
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

  const note = document.createElement("textarea");
  note.className = "note-input";
  note.placeholder = "Add instructor teaching tip (does not alter raw log/geometry provenance)...";
  note.value = step.instructor_note ?? "";
  note.addEventListener("input", () => {
    const v = note.value.trim();
    step.instructor_note = v ? note.value : null;
    scheduleExportRefresh();
  });
  card.appendChild(note);

  return card;
}

function moveStep(stepId, delta) {
  const ordered = [...state.payload.lesson.steps].sort((a, b) => a.display_order - b.display_order);
  const idx = ordered.findIndex((s) => s.step_id === stepId);
  const target = idx + delta;
  if (idx < 0 || target < 0 || target >= ordered.length) return;
  [ordered[idx], ordered[target]] = [ordered[target], ordered[idx]];
  ordered.forEach((s, i) => {
    s.display_order = i;
  });
  renderEditor();
  highlightSelectedStep();
  scheduleExportRefresh();
}

function renderSvg() {
  const { scene, scene_svg } = state.payload;
  el.svgStage.innerHTML = "";
  if (!scene_svg) {
    el.svgInfo.textContent = "No DXF geometry attached";
    el.svgStage.innerHTML = '<div class="muted center-msg">Attach an ASCII .DXF file to preview verified 2D geometry.</div>';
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
  el.logInfo.textContent = `${lines.length} raw transcript records`;
  el.rawLogViewer.innerHTML = "";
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

function highlightSelectedStep() {
  if (!state.payload) return;
  const step = state.payload.lesson.steps.find((s) => s.step_id === state.selectedStepId);

  el.stepsContainer.querySelectorAll(".step-card").forEach((c) => {
    c.classList.toggle("selected", c.dataset.stepId === state.selectedStepId);
  });

  // Highlight correlated DXF entities in SVG
  const handles = new Set(state.payload.step_handles[state.selectedStepId] || []);
  el.svgStage.querySelectorAll(".cad-entity").forEach((node) => {
    const h = node.getAttribute("data-handle");
    node.classList.toggle("is-highlighted", Boolean(h && handles.has(h)));
  });
  if (step) {
    el.svgHover.textContent = handles.size
      ? `${step.step_id} (${step.command}) matched handles: ${Array.from(handles).join(", ")}`
      : `${step.step_id} (${step.command}) · no direct DXF entity handle matched`;
  }

  // Highlight raw log lines and scroll first matching line into view
  let firstMatch = null;
  el.rawLogViewer.querySelectorAll(".log-row").forEach((row) => {
    const ls = Number(row.dataset.lineStart);
    const le = Number(row.dataset.lineEnd);
    const hit = Boolean(step && le >= step.line_start && ls <= step.line_end);
    row.classList.toggle("in-range", hit);
    if (hit && !firstMatch) firstMatch = row;
  });
  if (firstMatch) {
    firstMatch.scrollIntoView({ block: "center", behavior: "smooth" });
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
      setStatus(`Exported to ${savedPath}`, "ok");
    }
  } catch (err) {
    setStatus(`Export failed: ${err}`, "error");
  }
}

async function triggerPrintPdf() {
  if (!state.payload) return;
  await refreshExports();
  if (!state.lastExports?.html) return;
  // Extract the rendered standalone HTML body & embedded CSS into the dedicated print sheet.
  const parser = new DOMParser();
  const doc = parser.parseFromString(state.lastExports.html, "text/html");
  const styleText = doc.querySelector("style")?.textContent || "";
  const mainHtml = doc.querySelector("main")?.outerHTML || "";
  el.printSheet.innerHTML = "";
  const styleEl = document.createElement("style");
  styleEl.textContent = styleText;
  el.printSheet.appendChild(styleEl);
  const wrap = document.createElement("div");
  wrap.innerHTML = mainHtml;
  el.printSheet.appendChild(wrap);
  const cleanup = () => {
    el.printSheet.innerHTML = "";
  };
  window.addEventListener("afterprint", cleanup, { once: true });
  try {
    window.print();
  } finally {
    setTimeout(cleanup, 500);
  }
}

async function handlePickFile(kind) {
  try {
    const path = await invoke("pick_file_cmd", { kind });
    if (!path) return;
    if (kind === "dxf") {
      if (!state.payload?.log_path) {
        setStatus("Select a .LOG file first before attaching a .DXF drawing.", "error");
        return;
      }
      await loadSession(state.payload.log_path, path, true);
    } else {
      await loadSession(path, state.payload?.dxf_path || null, false);
    }
  } catch (err) {
    setStatus(`File picker error: ${err}`, "error");
  }
}

function wireEvents() {
  document.getElementById("btn-open-log").addEventListener("click", () => handlePickFile("log"));
  document.getElementById("btn-empty-log").addEventListener("click", () => handlePickFile("log"));
  document.getElementById("btn-open-dxf").addEventListener("click", () => handlePickFile("dxf"));
  document.getElementById("btn-load-sample").addEventListener("click", loadSampleSession);
  document.getElementById("btn-empty-sample").addEventListener("click", loadSampleSession);

  el.btnExportMd.addEventListener("click", () => runExportDialog("markdown"));
  el.btnExportHtml.addEventListener("click", () => runExportDialog("html"));
  el.btnExportJson.addEventListener("click", () => runExportDialog("lesson_json"));
  el.btnPrintPdf.addEventListener("click", triggerPrintPdf);

  el.chkDefaultFilter.addEventListener("change", () => {
    state.useDefaultFilter = el.chkDefaultFilter.checked;
    if (state.payload) loadSession(state.payload.log_path, state.payload.dxf_path, true);
  });
  el.chkWin1252.addEventListener("change", () => {
    state.allowWin1252 = el.chkWin1252.checked;
    if (state.payload) loadSession(state.payload.log_path, state.payload.dxf_path, true);
  });
  el.chkShowHidden.addEventListener("change", () => {
    state.showHiddenInEditor = el.chkShowHidden.checked;
    if (state.payload) renderEditor();
  });
  el.chkBadges.addEventListener("change", () => {
    state.showEpistemicBadges = el.chkBadges.checked;
    scheduleExportRefresh();
  });
  el.chkAppendix.addEventListener("change", () => {
    state.includeAppendix = el.chkAppendix.checked;
    scheduleExportRefresh();
  });

  el.inpTitle.addEventListener("input", () => {
    if (!state.payload) return;
    state.payload.lesson.title = el.inpTitle.value;
    scheduleExportRefresh();
  });
  el.inpSubtitle.addEventListener("input", () => {
    if (!state.payload) return;
    const v = el.inpSubtitle.value.trim();
    state.payload.lesson.subtitle = v ? el.inpSubtitle.value : null;
    scheduleExportRefresh();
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

  // Native Tauri drag-and-drop (.LOG and/or .DXF)
  if (tauriEvent?.listen) {
    tauriEvent.listen("tauri://drag-enter", () => el.dropzone.classList.add("drag-over"));
    tauriEvent.listen("tauri://drag-leave", () => el.dropzone.classList.remove("drag-over"));
    tauriEvent.listen("tauri://drag-drop", (event) => {
      el.dropzone.classList.remove("drag-over");
      const paths = event.payload?.paths || [];
      let droppedLog = null;
      let droppedDxf = null;
      for (const p of paths) {
        const lower = String(p).toLowerCase();
        if (lower.endsWith(".log") || lower.endsWith(".txt")) droppedLog = p;
        if (lower.endsWith(".dxf")) droppedDxf = p;
      }
      const nextLog = droppedLog || state.payload?.log_path;
      const nextDxf = droppedDxf || (droppedLog ? null : state.payload?.dxf_path);
      if (nextLog) {
        loadSession(nextLog, nextDxf, !droppedLog);
      } else {
        setStatus("Drop an AutoCAD .LOG file (with optional .DXF) to start a session.", "error");
      }
    });
  }
}

wireEvents();

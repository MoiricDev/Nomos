(function () {
  "use strict";
  const data = JSON.parse(document.getElementById("atlas-data").textContent);
  const kpiGrid = document.getElementById("kpi-grid");
  const tabBar = document.getElementById("tab-bar");
  const mainEl = document.getElementById("atlas-main");
  const searchInput = document.getElementById("atlas-search");
  const supToggle = document.getElementById("toggle-superseded");
  const schemeMeta = document.querySelector('meta[name="color-scheme"]');
  const themeBtns = Array.from(document.querySelectorAll("button.theme-btn"));

  let activeGraphInstance = null;

  function applyTheme(choice, persist) {
    const metaVal = choice === "system" ? "light dark" : choice;
    if (schemeMeta) schemeMeta.content = metaVal;
    if (persist) {
      try {
        if (choice === "system") localStorage.removeItem("color-scheme");
        else localStorage.setItem("color-scheme", choice);
      } catch (_) {}
    }
    const stored = (() => {
      try { return localStorage.getItem("color-scheme"); } catch (_) { return null; }
    })();
    const activeChoice = choice || stored || (schemeMeta && schemeMeta.content === "light dark" ? "system" : "light");
    for (const btn of themeBtns) {
      btn.setAttribute("aria-pressed", btn.dataset.theme === activeChoice ? "true" : "false");
    }
    window.dispatchEvent(new CustomEvent("atlas-theme-change"));
  }

  for (const btn of themeBtns) {
    btn.addEventListener("click", () => applyTheme(btn.dataset.theme, true));
  }
  window.addEventListener("storage", (ev) => {
    if (ev.key === "color-scheme") {
      applyTheme(ev.newValue || "system", false);
    }
  });
  applyTheme(
    (() => {
      try { return localStorage.getItem("color-scheme") || "light"; } catch (_) { return "light"; }
    })(),
    false
  );

  const notesByPath = new Map();
  for (const n of (data.obsidian && data.obsidian.notes) || []) {
    notesByPath.set(n.path, n);
  }

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined && text !== null) node.textContent = String(text);
    return node;
  }

  function badge(text, cls) {
    return el("span", "badge " + cls, text);
  }

  const obsCount = data.obsidian ? data.obsidian.note_count : 0;
  const kpis = [
    ["Live / Total Records", data.counts.live_records + " / " + data.counts.total_records],
    ["Revoked / Collapsed", data.counts.revoked_records + " / " + data.counts.collapsed_records],
    ["Studies (Frontier)", data.counts.experiments + " (" + data.frontier.length + ")"],
    ["Analyses / Cells", data.counts.analyses + " / " + data.counts.metric_cells],
    ["Lineage Edges", data.counts.lineage_edges],
    ["Support Groups", data.counts.support_groups],
    ["Dead Ends", data.dead_ends.length],
    ["Obsidian Notes", obsCount + " (" + (data.obsidian ? data.obsidian.resolved_wikilinks : 0) + " links)"],
  ];
  for (const [label, val] of kpis) {
    const card = el("div", "kpi");
    card.appendChild(el("div", "num", val));
    card.appendChild(el("div", "lbl", label));
    kpiGrid.appendChild(card);
  }

  const tabs = [
    ["graph", "Knowledge Graph"],
    ["obsidian", "Obsidian Notes (" + obsCount + ")"],
    ["frontier", "Frontier & Plan"],
    ["review", "Needs Review"],
    ["deadends", "Dead-End Registry"],
    ["analyses", "Analyses & Comparisons"],
    ["lineage", "Lineage & Hypergraph"],
    ["storage", "Storage Tiering"],
    ["records", "Records Index"],
  ];
  let activeTab = "graph";
  let activeGraphScope = "connected";
  let activeGraphMode = "3d";
  let showMiniGraph = true;
  let activeFolder = "ALL";
  let selectedNotePath = notesByPath.has("Home.md")
    ? "Home.md"
    : ((data.obsidian && data.obsidian.notes[0] && data.obsidian.notes[0].path) || null);

  function setTab(id, moveFocus) {
    activeTab = id;
    let selectedBtn = null;
    for (const btn of tabBar.querySelectorAll('button[role="tab"]')) {
      const isSelected = btn.dataset.tab === id;
      btn.setAttribute("aria-selected", isSelected ? "true" : "false");
      btn.toggleAttribute("focusgroupstart", isSelected);
      btn.tabIndex = isSelected ? 0 : -1;
      if (isSelected) selectedBtn = btn;
    }
    if (selectedBtn) {
      selectedBtn.scrollIntoView({ block: "nearest", inline: "nearest", container: "nearest" });
      if (moveFocus) selectedBtn.focus();
    }
    render();
  }

  function openStudy(studyId) {
    searchInput.value = studyId;
    setTab("analyses");
  }

  function openObsidianNote(path) {
    if (!notesByPath.has(path)) return;
    selectedNotePath = path;
    activeFolder = "ALL";
    if (activeTab !== "obsidian") {
      setTab("obsidian");
    } else {
      render();
    }
  }

  function makeTable(headers, rows, renderCell, regionLabel) {
    if (!rows.length) return el("div", "empty", "No matching entries.");
    const wrapper = el("div", "table-wrapper");
    wrapper.tabIndex = 0;
    wrapper.setAttribute("role", "region");
    wrapper.setAttribute("aria-label", regionLabel || "Data table");
    const tbl = el("table");
    const thead = el("thead");
    const hr = el("tr");
    for (const h of headers) {
      const th = el("th", null, h);
      th.scope = "col";
      hr.appendChild(th);
    }
    thead.appendChild(hr);
    tbl.appendChild(thead);
    const tbody = el("tbody");
    for (const row of rows) {
      const tr = el("tr");
      renderCell(tr, row);
      const cells = tr.children;
      for (let idx = 0; idx < cells.length && idx < headers.length; idx++) {
        if (cells[idx].tagName === "TD") {
          cells[idx].dataset.label = headers[idx];
        }
      }
      tbody.appendChild(tr);
    }
    tbl.appendChild(tbody);
    wrapper.appendChild(tbl);
    return wrapper;
  }

  function matchQuery(obj, q) {
    if (!q) return true;
    return JSON.stringify(obj).toLowerCase().includes(q);
  }

  function renderInline(parent, text, wikilinkIndex) {
    const tokenRe = /(\[\[[^\]\n]+\]\]|`[^`\n]+`|\*\*[^*\n]+\*\*|\*[^*\n]+\*|\[[^\]\n]+\]\((https?:\/\/[^\s)]+)\))/g;
    let last = 0;
    let m;
    while ((m = tokenRe.exec(text)) !== null) {
      if (m.index > last) {
        parent.appendChild(document.createTextNode(text.slice(last, m.index)));
      }
      const tok = m[0];
      if (tok.startsWith("[[") && tok.endsWith("]]")) {
        const inner = tok.slice(2, -2);
        const [targetPart, aliasPart] = inner.split("|");
        const rawTarget = (targetPart || "").split("#")[0].trim();
        const label = (aliasPart || rawTarget.split("/").pop() || inner).trim();
        const resolved = wikilinkIndex.get(rawTarget.toLowerCase()) || null;
        const btn = el("button", resolved ? "wikilink" : "wikilink broken", label);
        btn.type = "button";
        if (resolved) {
          btn.title = "Open note: " + resolved;
          btn.addEventListener("click", () => openObsidianNote(resolved));
        } else {
          btn.title = "Unresolved wikilink: " + rawTarget;
        }
        parent.appendChild(btn);
      } else if (tok.startsWith("`") && tok.endsWith("`")) {
        parent.appendChild(el("code", null, tok.slice(1, -1)));
      } else if (tok.startsWith("**") && tok.endsWith("**")) {
        parent.appendChild(el("strong", null, tok.slice(2, -2)));
      } else if (tok.startsWith("*") && tok.endsWith("*")) {
        parent.appendChild(el("em", null, tok.slice(1, -1)));
      } else if (tok.startsWith("[")) {
        const splitIdx = tok.indexOf("](");
        const label = tok.slice(1, splitIdx);
        const href = tok.slice(splitIdx + 2, -1);
        const a = el("a", "md-link", label);
        a.href = href;
        a.target = "_blank";
        a.rel = "noopener noreferrer";
        parent.appendChild(a);
      }
      last = tokenRe.lastIndex;
    }
    if (last < text.length) {
      parent.appendChild(document.createTextNode(text.slice(last)));
    }
  }

  function renderMarkdown(container, note) {
    const wikilinkIndex = new Map();
    for (const wl of note.wikilinks || []) {
      if (wl.resolved_path) {
        wikilinkIndex.set(wl.raw_target.toLowerCase(), wl.resolved_path);
      }
    }
    const lines = (note.body || "").split(/\r?\n/);
    let i = 0;
    while (i < lines.length) {
      const line = lines[i];
      const trimmed = line.trim();
      if (!trimmed) { i++; continue; }

      if (trimmed.startsWith("```")) {
        const codeLines = [];
        i++;
        while (i < lines.length && !lines[i].trim().startsWith("```")) {
          codeLines.push(lines[i]);
          i++;
        }
        if (i < lines.length) i++;
        const pre = el("pre");
        pre.appendChild(el("code", null, codeLines.join("\n")));
        container.appendChild(pre);
        continue;
      }

      const hMatch = /^(#{1,6})\s+(.*)$/.exec(trimmed);
      if (hMatch) {
        const h = el("h" + hMatch[1].length);
        renderInline(h, hMatch[2], wikilinkIndex);
        container.appendChild(h);
        i++;
        continue;
      }

      if (trimmed === "---" || trimmed === "***") {
        container.appendChild(el("hr"));
        i++;
        continue;
      }

      if (trimmed.startsWith(">")) {
        const qLines = [];
        while (i < lines.length && lines[i].trim().startsWith(">")) {
          qLines.push(lines[i].trim().replace(/^>\s?/, ""));
          i++;
        }
        const calloutMatch = /^\[!([A-Za-z]+)\]\s*(.*)$/.exec(qLines[0] || "");
        if (calloutMatch) {
          const kind = calloutMatch[1].toUpperCase();
          const cls = kind === "WARNING" || kind === "IMPORTANT"
            ? "md-callout c-warn"
            : (kind === "CAUTION" || kind === "DANGER" ? "md-callout c-bad"
              : (kind === "TIP" ? "md-callout c-tip" : "md-callout"));
          const box = el("div", cls);
          box.appendChild(el("div", "md-callout-title", kind + (calloutMatch[2] ? " — " + calloutMatch[2] : "")));
          for (const ql of qLines.slice(1)) {
            if (!ql.trim()) continue;
            const p = el("p");
            renderInline(p, ql, wikilinkIndex);
            box.appendChild(p);
          }
          container.appendChild(box);
        } else {
          const bq = el("blockquote");
          for (const ql of qLines) {
            const p = el("p");
            renderInline(p, ql, wikilinkIndex);
            bq.appendChild(p);
          }
          container.appendChild(bq);
        }
        continue;
      }

      if (trimmed.startsWith("|") && i + 1 < lines.length && /^\|?[\s:-]+\|/.test(lines[i + 1].trim())) {
        const parseRow = (r) => r.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map(c => c.trim());
        const headers = parseRow(trimmed);
        i += 2;
        const rows = [];
        while (i < lines.length && lines[i].trim().startsWith("|")) {
          rows.push(parseRow(lines[i]));
          i++;
        }
        const wrapper = el("div", "table-wrapper");
        wrapper.tabIndex = 0;
        wrapper.setAttribute("role", "region");
        wrapper.setAttribute("aria-label", "Note table");
        const tbl = el("table");
        const thead = el("thead");
        const hr = el("tr");
        for (const h of headers) { const th = el("th"); th.scope = "col"; renderInline(th, h, wikilinkIndex); hr.appendChild(th); }
        thead.appendChild(hr);
        tbl.appendChild(thead);
        const tbody = el("tbody");
        for (const r of rows) {
          const tr = el("tr");
          for (let c = 0; c < headers.length; c++) {
            const td = el("td");
            td.dataset.label = headers[c];
            renderInline(td, r[c] || "", wikilinkIndex);
            tr.appendChild(td);
          }
          tbody.appendChild(tr);
        }
        tbl.appendChild(tbody);
        wrapper.appendChild(tbl);
        container.appendChild(wrapper);
        continue;
      }

      if (/^[-*+]\s+/.test(trimmed) || /^\d+\.\s+/.test(trimmed)) {
        const ordered = /^\d+\.\s+/.test(trimmed);
        const list = el(ordered ? "ol" : "ul");
        const itemRe = ordered ? /^\d+\.\s+(.*)$/ : /^[-*+]\s+(.*)$/;
        while (i < lines.length && itemRe.test(lines[i].trim())) {
          const itemText = itemRe.exec(lines[i].trim())[1];
          const li = el("li");
          const taskMatch = /^\[( |x|X)\]\s+(.*)$/.exec(itemText);
          if (taskMatch) {
            const cb = document.createElement("input");
            cb.type = "checkbox";
            cb.disabled = true;
            cb.checked = taskMatch[1].toLowerCase() === "x";
            li.appendChild(cb);
            li.appendChild(document.createTextNode(" "));
            renderInline(li, taskMatch[2], wikilinkIndex);
          } else {
            renderInline(li, itemText, wikilinkIndex);
          }
          list.appendChild(li);
          i++;
        }
        container.appendChild(list);
        continue;
      }

      const pLines = [trimmed];
      i++;
      while (
        i < lines.length &&
        lines[i].trim() &&
        !lines[i].trim().startsWith("#") &&
        !lines[i].trim().startsWith("```") &&
        !lines[i].trim().startsWith(">") &&
        !lines[i].trim().startsWith("|") &&
        !/^[-*+]\s+/.test(lines[i].trim()) &&
        !/^\d+\.\s+/.test(lines[i].trim())
      ) {
        pLines.push(lines[i].trim());
        i++;
      }
      const p = el("p");
      renderInline(p, pLines.join(" "), wikilinkIndex);
      container.appendChild(p);
    }
  }

  function renderObsidian(sec, q) {
    const obs = data.obsidian || { notes: [], folders: [], vault_path: "" };
    const toolbar = el("div", "obs-toolbar");
    const addPill = (label, folderKey) => {
      const btn = el("button", "pill" + (activeFolder === folderKey ? " active" : ""), label);
      btn.type = "button";
      btn.addEventListener("click", () => { activeFolder = folderKey; render(); });
      toolbar.appendChild(btn);
    };
    addPill("All (" + obs.note_count + ")", "ALL");
    for (const f of obs.folders || []) {
      addPill(f.name + " (" + f.count + ")", f.name);
    }
    sec.appendChild(toolbar);

    const filtered = (obs.notes || []).filter(n => {
      if (activeFolder !== "ALL" && n.folder !== activeFolder) return false;
      if (!q) return true;
      return (
        n.title.toLowerCase().includes(q) ||
        n.path.toLowerCase().includes(q) ||
        n.tags.some(t => t.toLowerCase().includes(q)) ||
        n.study_refs.some(s => s.toLowerCase().includes(q)) ||
        n.body.toLowerCase().includes(q)
      );
    });

    if (!filtered.length) {
      sec.appendChild(el("div", "empty", "No Obsidian notes match the current filter."));
      return;
    }

    let current = filtered.find(n => n.path === selectedNotePath) || filtered[0];
    selectedNotePath = current.path;

    const layout = el("div", "obs-layout");
    const list = el("div", "obs-list");
    filtered.forEach((n, idx) => {
      const cls = "obs-item" + (n.path === current.path ? " selected" : "") + (idx >= 12 ? " obs-item-deferred" : "");
      const item = el("button", cls);
      item.type = "button";
      item.appendChild(el("div", "obs-item-title", n.title));
      item.appendChild(el("div", "obs-item-path", n.path));
      if (n.excerpt) item.appendChild(el("div", "obs-item-excerpt", n.excerpt));
      item.addEventListener("click", () => { selectedNotePath = n.path; render(); });
      list.appendChild(item);
    });

    const reader = el("article", "obs-reader");
    const head = el("div", "obs-head");
    head.appendChild(el("h2", null, current.title));
    head.appendChild(el("div", "obs-item-path", obs.vault_path + "/" + current.path));

    const chips = el("div", "obs-chips");
    chips.appendChild(badge(current.folder, "b-accent"));
    const graphToggleBtn = el("button", "chip-btn", showMiniGraph ? "Hide local graph" : "Show local graph");
    graphToggleBtn.type = "button";
    graphToggleBtn.addEventListener("click", () => { showMiniGraph = !showMiniGraph; render(); });
    chips.appendChild(graphToggleBtn);
    for (const tag of current.tags || []) {
      chips.appendChild(badge("#" + tag, "b-info"));
    }
    for (const st of current.study_refs || []) {
      const btn = el("button", "chip-btn", "Study " + st);
      btn.type = "button";
      btn.title = "Jump to Violet analyses for " + st;
      btn.addEventListener("click", () => openStudy(st));
      chips.appendChild(btn);
    }
    head.appendChild(chips);

    const fmEntries = Object.entries(current.frontmatter || {});
    if (fmEntries.length) {
      const fmGrid = el("div", "fm-grid");
      for (const [k, v] of fmEntries) {
        const cell = el("div");
        cell.appendChild(el("span", "fm-key", k + ": "));
        cell.appendChild(el("span", null, v));
        fmGrid.appendChild(cell);
      }
      head.appendChild(fmGrid);
    }
    reader.appendChild(head);

    if (showMiniGraph && window.VioletAtlasGraph) {
      const localGraph = window.VioletAtlasGraph.buildUnifiedGraph(data, {
        scope: "local",
        centerPath: current.path,
      });
      if (localGraph.nodes.length > 1) {
        const miniHost = el("div", "mini-graph-box");
        reader.appendChild(miniHost);
        activeGraphInstance = window.VioletAtlasGraph.mountGraph(miniHost, localGraph, {
          height: 250,
          centerId: "note:" + current.path,
          ariaLabel: "Local wiki neighborhood graph for " + current.title,
          onActivate: (nd) => {
            if (nd.kind === "note" && nd.meta && nd.meta.path && nd.meta.path !== current.path) {
              openObsidianNote(nd.meta.path);
            } else if (nd.kind === "study" && nd.meta && nd.meta.id) {
              openStudy(nd.meta.id);
            }
          },
        });
      }
    }

    const bodyDiv = el("div", "md-body");
    renderMarkdown(bodyDiv, current);
    reader.appendChild(bodyDiv);

    if (current.backlinks && current.backlinks.length) {
      const bl = el("div", "obs-backlinks");
      bl.appendChild(el("h3", null, "Backlinks (" + current.backlinks.length + ")"));
      const blChips = el("div", "obs-chips");
      for (const srcPath of current.backlinks) {
        const srcNote = notesByPath.get(srcPath);
        const btn = el("button", "wikilink", srcNote ? srcNote.title : srcPath);
        btn.type = "button";
        btn.title = srcPath;
        btn.addEventListener("click", () => openObsidianNote(srcPath));
        blChips.appendChild(btn);
      }
      bl.appendChild(blChips);
      reader.appendChild(bl);
    }

    layout.appendChild(list);
    layout.appendChild(reader);
    sec.appendChild(layout);
  }

  function renderKnowledgeGraph(sec, q) {
    if (!window.VioletAtlasGraph) {
      sec.appendChild(el("div", "empty", "Graph renderer unavailable."));
      return;
    }
    const toolbar = el("div", "obs-toolbar");
    const scopes = [
      ["connected", "All Connected (Wiki + Studies)"],
      ["wiki", "Obsidian Wiki Links"],
      ["studies", "Violet Studies & Lineage"],
    ];
    for (const [key, label] of scopes) {
      const btn = el("button", "pill" + (activeGraphScope === key ? " active" : ""), label);
      btn.type = "button";
      btn.addEventListener("click", () => { activeGraphScope = key; render(); });
      toolbar.appendChild(btn);
    }
    const mode3dBtn = el("button", "pill" + (activeGraphMode === "3d" ? " active" : ""), "3D Orrery");
    mode3dBtn.type = "button";
    mode3dBtn.addEventListener("click", () => { activeGraphMode = "3d"; render(); });
    const mode2dBtn = el("button", "pill" + (activeGraphMode === "2d" ? " active" : ""), "2D Flat");
    mode2dBtn.type = "button";
    mode2dBtn.addEventListener("click", () => { activeGraphMode = "2d"; render(); });
    toolbar.appendChild(mode3dBtn);
    toolbar.appendChild(mode2dBtn);
    sec.appendChild(toolbar);

    const legend = el("div", "graph-legend");
    const legendItems = [
      ["#4f46a8", "Root / Home"],
      ["#2563eb", "Projects"],
      ["#1e7a48", "Notes"],
      ["#8b5cf6", "Violet Sources"],
      ["#b45309", "Violet Studies (X-00..X-38)"],
    ];
    for (const [color, lbl] of legendItems) {
      const sp = el("span");
      const dot = el("span", "legend-dot");
      dot.style.backgroundColor = color;
      sp.appendChild(dot);
      sp.appendChild(document.createTextNode(lbl));
      legend.appendChild(sp);
    }
    sec.appendChild(legend);

    const graph = window.VioletAtlasGraph.buildUnifiedGraph(data, {
      scope: activeGraphScope,
      query: q,
    });
    if (!graph.nodes.length) {
      sec.appendChild(el("div", "empty", "No connected graph nodes match the current filter."));
      return;
    }

    const layout = el("div", "graph-layout");
    const canvasHost = el("div");
    const inspector = el("aside", "graph-inspector");
    inspector.appendChild(el("h3", null, "Node Inspector"));
    inspector.appendChild(el("p", "meta-line", "Click any node to inspect connections or open its Obsidian note / Violet study."));

    function updateInspector(nd) {
      inspector.replaceChildren();
      inspector.appendChild(el("h3", null, nd.label));
      const chips = el("div", "obs-chips");
      chips.appendChild(badge(nd.kind === "study" ? "Violet Study" : "Obsidian Note", nd.kind === "study" ? "b-warn" : "b-accent"));
      if (nd.role) chips.appendChild(badge("orbit: " + nd.role, "b-live"));
      chips.appendChild(badge(nd.degree + " links", "b-info"));
      inspector.appendChild(chips);
      if (nd.kind === "note" && nd.meta) {
        inspector.appendChild(el("p", "obs-item-path", nd.meta.path));
        if (nd.meta.excerpt) inspector.appendChild(el("p", null, nd.meta.excerpt));
        const openBtn = el("button", "pill active", "Open Obsidian Note");
        openBtn.type = "button";
        openBtn.addEventListener("click", () => openObsidianNote(nd.meta.path));
        inspector.appendChild(openBtn);
      } else if (nd.kind === "study" && nd.meta) {
        if (nd.meta.current_position) inspector.appendChild(el("p", "meta-line", "State: " + nd.meta.current_position));
        if (nd.meta.question) inspector.appendChild(el("p", null, nd.meta.question));
        const openBtn = el("button", "pill active", "Inspect Study in Analyses");
        openBtn.type = "button";
        openBtn.addEventListener("click", () => openStudy(nd.meta.id));
        inspector.appendChild(openBtn);
      }
    }

    layout.appendChild(canvasHost);
    layout.appendChild(inspector);
    sec.appendChild(layout);

    const use3d = activeGraphMode === "3d" && window.VioletAtlasGraph3D;
    activeGraphInstance = use3d
      ? window.VioletAtlasGraph3D.mountGraph3D(canvasHost, graph, {
          height: 560,
          ariaLabel: "Interactive Three.js 3D Violet and Obsidian knowledge graph",
          onSelect: updateInspector,
          onActivate: updateInspector,
        })
      : window.VioletAtlasGraph.mountGraph(canvasHost, graph, {
          height: 540,
          ariaLabel: "Interactive 2D Violet and Obsidian knowledge graph",
          onSelect: updateInspector,
          onActivate: updateInspector,
        });
  }

  function render() {
    if (activeGraphInstance) {
      activeGraphInstance.destroy();
      activeGraphInstance = null;
    }
    const q = searchInput.value.trim().toLowerCase();
    const showSup = supToggle.checked;
    mainEl.replaceChildren();
    const sec = el("section", "view active");
    sec.setAttribute("role", "tabpanel");
    sec.setAttribute("aria-labelledby", "tab-" + activeTab);

    if (activeTab === "graph") {
      renderKnowledgeGraph(sec, q);
    } else if (activeTab === "obsidian") {
      renderObsidian(sec, q);
    } else if (activeTab === "frontier") {
      const rows = data.study_plan.filter(r => matchQuery(r, q));
      sec.appendChild(makeTable(
        ["Pos", "Study", "State", "Owner / Model", "Policy & Limits", "Next Decision / Question"],
        rows,
        (tr, r) => {
          tr.appendChild(el("td", "mono", r.position));
          tr.appendChild(el("td", "mono", r.id + " (" + r.family + ")"));
          const stCls = r.current_position === "complete" || r.current_position === "pilot_verified"
            ? "b-live" : (r.current_position === "not_promoted" ? "b-warn" : "b-info");
          const tdSt = el("td"); tdSt.appendChild(badge(r.current_position, stCls)); tr.appendChild(tdSt);
          tr.appendChild(el("td", null, r.owner + " / " + r.model));
          const ramGb = ((r.ram_bytes || 0) / 1e9).toFixed(1) + "G RAM";
          const vramGb = ((r.vram_bytes || 0) / 1e9).toFixed(1) + "G VRAM";
          tr.appendChild(el("td", "mono", r.policy_revision + " | " + ramGb + " | " + vramGb));
          tr.appendChild(el("td", null, (r.next_decision || "") + " — " + (r.question || "")));
        }
      ));
    } else if (activeTab === "review") {
      const rows = data.needs_review.filter(r => matchQuery(r, q));
      sec.appendChild(makeTable(
        ["Record", "Support Status", "Groups (Surv/Total)", "Live?", "Detail"],
        rows,
        (tr, r) => {
          tr.appendChild(el("td", "mono", r.record_id + " (" + r.kind + ")"));
          const cls = r.support_status === "collapsed_support" ? "b-bad" : (r.support_status === "surviving_alternate" ? "b-warn" : "b-info");
          const tdS = el("td"); tdS.appendChild(badge(r.support_status, cls)); tr.appendChild(tdS);
          tr.appendChild(el("td", "mono", r.surviving_groups + " / " + r.total_groups + " (collapsed=" + r.collapsed_groups + ")"));
          tr.appendChild(el("td", "mono", r.is_live ? "yes" : "no"));
          tr.appendChild(el("td", null, r.detail));
        }
      ));
    } else if (activeTab === "deadends") {
      const rows = data.dead_ends.filter(r => matchQuery(r, q));
      sec.appendChild(makeTable(
        ["Seq", "Record", "Study", "Disposition", "Reason", "Reopen Trigger"],
        rows,
        (tr, r) => {
          tr.appendChild(el("td", "mono", r.seq_order !== null ? "#" + r.seq_order : "-"));
          tr.appendChild(el("td", "mono", r.record_id));
          tr.appendChild(el("td", "mono", r.study || "-"));
          const tdD = el("td"); tdD.appendChild(badge(r.relation + " / " + r.disposition, "b-bad")); tr.appendChild(tdD);
          tr.appendChild(el("td", null, r.reason));
          tr.appendChild(el("td", null, r.reopen_trigger));
        }
      ));
    } else if (activeTab === "analyses") {
      const rows = data.analyses.filter(r => (showSup || r.is_live) && matchQuery(r, q));
      sec.appendChild(makeTable(
        ["Analysis", "Study", "Arms (Challenger vs Control)", "Delta", "Status / Disposition", "Estimand"],
        rows,
        (tr, r) => {
          tr.appendChild(el("td", "mono", r.analysis_id));
          tr.appendChild(el("td", "mono", r.study));
          tr.appendChild(el("td", "mono", r.challenger_arm + " vs " + r.control_arm + " [" + r.cohort_id + "]"));
          tr.appendChild(el("td", "mono", r.point_delta !== null ? Number(r.point_delta).toFixed(4) : "n/a"));
          const tdS = el("td");
          const cls = r.disposition === "promoted" ? "b-live" : (r.disposition === "superseded" || r.disposition === "invalidated_methodology" ? "b-bad" : "b-warn");
          tdS.appendChild(badge(r.canonical_status + "/" + r.disposition, cls));
          tr.appendChild(tdS);
          tr.appendChild(el("td", null, r.estimand));
        }
      ));
    } else if (activeTab === "lineage") {
      const lRows = data.lineage.filter(r => matchQuery(r, q));
      sec.appendChild(makeTable(
        ["Seq", "Edge", "As Of / Actor", "Transition", "Reason / Reopen Trigger"],
        lRows,
        (tr, r) => {
          tr.appendChild(el("td", "mono", r.seq_order));
          tr.appendChild(el("td", "mono", r.edge_id));
          tr.appendChild(el("td", "mono", r.as_of + " (" + r.actor + ")"));
          tr.appendChild(el("td", "mono", r.source_id + " --" + r.relation + " (" + r.target_disposition + ")--> " + r.target_id));
          tr.appendChild(el("td", null, r.reason + " [Reopen: " + (r.reopen_trigger || "n/a") + "]"));
        }
      ));
      sec.appendChild(el("h3", null, "Disjunctive-Conjunctive Support Groups"));
      const sgRows = data.support_groups.filter(r => matchQuery(r, q));
      sec.appendChild(makeTable(
        ["Group ID", "Record", "State", "Premises (Conjunction)", "Rationale"],
        sgRows,
        (tr, r) => {
          tr.appendChild(el("td", "mono", r.group_id));
          tr.appendChild(el("td", "mono", r.record_id));
          const tdS = el("td"); tdS.appendChild(badge(r.group_surviving ? "SURVIVING" : "COLLAPSED", r.group_surviving ? "b-live" : "b-bad")); tr.appendChild(tdS);
          tr.appendChild(el("td", "mono", r.premises || "(authorized foundation)"));
          tr.appendChild(el("td", null, r.rationale));
        }
      ));
    } else if (activeTab === "storage") {
      const rows = data.storage_bundles.filter(r => matchQuery(r, q));
      sec.appendChild(makeTable(
        ["Bundle", "Tier", "Custody", "Status", "Size", "Local / Remote"],
        rows,
        (tr, r) => {
          tr.appendChild(el("td", "mono", r.bundle_id));
          tr.appendChild(el("td", "mono", r.tier));
          tr.appendChild(el("td", "mono", r.custody_class));
          const tdS = el("td"); tdS.appendChild(badge(r.status, r.status === "local_only" ? "b-info" : "b-live")); tr.appendChild(tdS);
          tr.appendChild(el("td", "mono", ((r.exclusive_bytes || 0) / (1024 * 1024)).toFixed(2) + " MiB"));
          tr.appendChild(el("td", "mono", r.local_path + (r.remote_path ? " -> " + r.remote_path : "")));
        }
      ));
    } else if (activeTab === "records") {
      const rows = data.records.filter(r => (showSup || r.is_live) && matchQuery(r, q)).slice(0, 400);
      sec.appendChild(makeTable(
        ["ID", "Kind", "Status", "Origin", "Excerpt"],
        rows,
        (tr, r) => {
          tr.appendChild(el("td", "mono", r.id));
          tr.appendChild(el("td", "mono", r.kind));
          const st = r.is_live ? "LIVE" : (r.is_revoked ? "REVOKED" : "COLLAPSED");
          const tdS = el("td"); tdS.appendChild(badge(st, r.is_live ? "b-live" : "b-bad")); tr.appendChild(tdS);
          tr.appendChild(el("td", "mono", r.origin));
          tr.appendChild(el("td", null, (r.body || "").slice(0, 220)));
        }
      ));
    }
    mainEl.appendChild(sec);
  }

  tabs.forEach(([id, label], idx) => {
    const isSelected = id === activeTab;
    const btn = el("button", "tab", label);
    btn.type = "button";
    btn.id = "tab-" + id;
    btn.setAttribute("role", "tab");
    btn.setAttribute("aria-selected", isSelected ? "true" : "false");
    btn.toggleAttribute("focusgroupstart", isSelected);
    btn.tabIndex = isSelected ? 0 : -1;
    btn.dataset.tab = id;
    btn.addEventListener("click", () => setTab(id, false));
    btn.addEventListener("keydown", (ev) => {
      if (ev.key === "ArrowRight") {
        ev.preventDefault();
        setTab(tabs[(idx + 1) % tabs.length][0], true);
      } else if (ev.key === "ArrowLeft") {
        ev.preventDefault();
        setTab(tabs[(idx - 1 + tabs.length) % tabs.length][0], true);
      } else if (ev.key === "Home") {
        ev.preventDefault();
        setTab(tabs[0][0], true);
      } else if (ev.key === "End") {
        ev.preventDefault();
        setTab(tabs[tabs.length - 1][0], true);
      }
    });
    tabBar.appendChild(btn);
  });
  searchInput.addEventListener("input", render);
  supToggle.addEventListener("change", render);
  render();
})();

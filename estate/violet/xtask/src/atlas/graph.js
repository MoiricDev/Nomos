(function () {
  "use strict";

  const reducedMotionMq = window.matchMedia("(prefers-reduced-motion: reduce)");

  function cssVar(name, fallback) {
    const val = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
    return val || fallback;
  }

  function themeColors() {
    const isLight =
      getComputedStyle(document.documentElement).colorScheme === "light" ||
      document.querySelector('meta[name="color-scheme"]')?.content === "light" ||
      (document.querySelector('meta[name="color-scheme"]')?.content === "light dark" &&
        !window.matchMedia("(prefers-color-scheme: dark)").matches);
    return isLight
      ? {
          bg: "#f3efe6",
          grid: "rgba(90, 84, 72, 0.07)",
          edgeWiki: "rgba(92, 102, 128, 0.28)",
          edgeStudy: "rgba(42, 122, 92, 0.34)",
          edgeLineage: "rgba(176, 104, 24, 0.42)",
          edgeActive: "#4f46a8",
          pulseWiki: "#4f46a8",
          pulseStudy: "#1e7a48",
          pulseLineage: "#b45309",
          text: "#22252c",
          textDim: "rgba(34, 37, 44, 0.35)",
          ring: "#4f46a8",
          nodeBorder: "#fdfcf9",
          groups: {
            root: "#4f46a8",
            projects: "#2563eb",
            notes: "#1e7a48",
            violet: "#8b5cf6",
            other: "#64748b",
            study: "#b45309",
          },
        }
      : {
          bg: "#1e2128",
          grid: "rgba(210, 218, 232, 0.05)",
          edgeWiki: "rgba(170, 180, 200, 0.22)",
          edgeStudy: "rgba(104, 198, 152, 0.28)",
          edgeLineage: "rgba(224, 174, 96, 0.36)",
          edgeActive: "#a59bf7",
          pulseWiki: "#a59bf7",
          pulseStudy: "#6ee7b7",
          pulseLineage: "#f5c469",
          text: "#cfd4de",
          textDim: "rgba(207, 212, 222, 0.28)",
          ring: "#a59bf7",
          nodeBorder: "#262a33",
          groups: {
            root: "#a59bf7",
            projects: "#7db3f8",
            notes: "#6ee7b7",
            violet: "#c4b5fd",
            other: "#94a3b8",
            study: "#f5c469",
          },
        };
  }

  function classifyGroup(note) {
    const f = (note.folder || "").toLowerCase();
    if (f === "root") return "root";
    if (f === "projects") return "projects";
    if (f === "notes") return "notes";
    if (f.includes("violet")) return "violet";
    return "other";
  }

  function buildUnifiedGraph(data, opts) {
    const scope = opts.scope || "connected";
    const filter = (opts.query || "").trim().toLowerCase();
    const centerPath = opts.centerPath || null;

    const nodesMap = new Map();
    const edges = [];
    const edgeSet = new Set();

    const addNode = (id, label, kind, group, meta) => {
      if (!nodesMap.has(id)) {
        nodesMap.set(id, {
          id, label, kind, group, meta,
          degree: 0, x: 0, y: 0, vx: 0, vy: 0, fx: null, fy: null,
        });
      }
      return nodesMap.get(id);
    };

    const addEdge = (src, dst, kind) => {
      if (src === dst) return;
      const key = src + "->" + dst + ":" + kind;
      if (edgeSet.has(key)) return;
      edgeSet.add(key);
      edges.push({ src, dst, kind, phase: (edges.length * 0.237) % 1 });
    };

    const obsNotes = (data.obsidian && data.obsidian.notes) || [];
    const notesByPath = new Map(obsNotes.map((n) => [n.path, n]));

    if (scope === "local" && centerPath && notesByPath.has(centerPath)) {
      const center = notesByPath.get(centerPath);
      addNode("note:" + center.path, center.title, "note", classifyGroup(center), center);
      for (const wl of center.wikilinks || []) {
        if (wl.resolved_path && notesByPath.has(wl.resolved_path)) {
          const target = notesByPath.get(wl.resolved_path);
          addNode("note:" + target.path, target.title, "note", classifyGroup(target), target);
          addEdge("note:" + center.path, "note:" + target.path, "wiki");
        }
      }
      for (const srcPath of center.backlinks || []) {
        if (notesByPath.has(srcPath)) {
          const src = notesByPath.get(srcPath);
          addNode("note:" + src.path, src.title, "note", classifyGroup(src), src);
          addEdge("note:" + src.path, "note:" + center.path, "wiki");
        }
      }
      for (const st of center.study_refs || []) {
        const sp = (data.study_plan || []).find((r) => r.id === st);
        addNode("study:" + st, st, "study", "study", sp || { id: st });
        addEdge("note:" + center.path, "study:" + st, "study");
      }
    } else {
      const includeWiki = scope !== "studies";
      const includeStudies = scope !== "wiki";

      if (includeWiki) {
        for (const n of obsNotes) {
          const hasLinks = (n.wikilinks && n.wikilinks.some((w) => w.resolved_path)) ||
            (n.backlinks && n.backlinks.length > 0) ||
            (includeStudies && n.study_refs && n.study_refs.length > 0);
          if (scope === "connected" && !hasLinks && !filter) continue;
          if (filter && !(n.title.toLowerCase().includes(filter) || n.path.toLowerCase().includes(filter))) {
            continue;
          }
          addNode("note:" + n.path, n.title, "note", classifyGroup(n), n);
        }
        for (const n of obsNotes) {
          const srcId = "note:" + n.path;
          if (!nodesMap.has(srcId)) continue;
          for (const wl of n.wikilinks || []) {
            if (wl.resolved_path && nodesMap.has("note:" + wl.resolved_path)) {
              addEdge(srcId, "note:" + wl.resolved_path, "wiki");
            }
          }
        }
      }

      if (includeStudies) {
        for (const sp of data.study_plan || []) {
          if (filter && !(sp.id.toLowerCase().includes(filter) || (sp.question || "").toLowerCase().includes(filter))) {
            continue;
          }
          addNode("study:" + sp.id, sp.id, "study", "study", sp);
        }
        for (const n of obsNotes) {
          const srcId = "note:" + n.path;
          if (!nodesMap.has(srcId)) continue;
          for (const st of n.study_refs || []) {
            const stId = "study:" + st;
            if (nodesMap.has(stId)) {
              addEdge(srcId, stId, "study");
            }
          }
        }
        for (const el of data.lineage || []) {
          const sMatch = /X-\d\d/.exec(el.source_id || "");
          const tMatch = /X-\d\d/.exec(el.target_id || "");
          if (sMatch && tMatch && sMatch[0] !== tMatch[0]) {
            const sId = "study:" + sMatch[0];
            const tId = "study:" + tMatch[0];
            if (nodesMap.has(sId) && nodesMap.has(tId)) {
              addEdge(sId, tId, "lineage");
            }
          }
        }
      }
    }

    // Cap to top 180 highest-degree nodes so physics stays silky 60fps
    for (const e of edges) {
      const a = nodesMap.get(e.src);
      const b = nodesMap.get(e.dst);
      if (a) a.degree++;
      if (b) b.degree++;
    }
    let nodes = Array.from(nodesMap.values());
    if (nodes.length > 180) {
      nodes.sort((a, b) => b.degree - a.degree || a.id.localeCompare(b.id));
      nodes = nodes.slice(0, 180);
      const keep = new Set(nodes.map((n) => n.id));
      const keptEdges = edges.filter((e) => keep.has(e.src) && keep.has(e.dst));
      return { nodes, edges: keptEdges };
    }
    return { nodes, edges };
  }

  function mountGraph(hostEl, graph, opts) {
    const height = opts.height || 540;
    const onSelect = opts.onSelect || (() => {});
    const onActivate = opts.onActivate || (() => {});
    const centerId = opts.centerId || null;

    hostEl.replaceChildren();
    const wrap = document.createElement("div");
    wrap.className = "graph-canvas-wrap";
    wrap.style.height = height + "px";

    const canvas = document.createElement("canvas");
    canvas.className = "graph-canvas";
    canvas.setAttribute("role", "img");
    canvas.setAttribute("aria-label", opts.ariaLabel || "Interactive force-directed knowledge graph");
    wrap.appendChild(canvas);

    const hud = document.createElement("div");
    hud.className = "graph-hud";
    const pauseBtn = document.createElement("button");
    pauseBtn.type = "button";
    pauseBtn.className = "pill";
    const resetBtn = document.createElement("button");
    resetBtn.type = "button";
    resetBtn.className = "pill";
    resetBtn.textContent = "Reset view";
    const zoomInBtn = document.createElement("button");
    zoomInBtn.type = "button";
    zoomInBtn.className = "pill";
    zoomInBtn.textContent = "+";
    zoomInBtn.title = "Zoom in";
    const zoomOutBtn = document.createElement("button");
    zoomOutBtn.type = "button";
    zoomOutBtn.className = "pill";
    zoomOutBtn.textContent = "−";
    zoomOutBtn.title = "Zoom out";
    hud.append(pauseBtn, zoomInBtn, zoomOutBtn, resetBtn);
    wrap.appendChild(hud);

    const statusLine = document.createElement("div");
    statusLine.className = "graph-status";
    statusLine.textContent = graph.nodes.length + " nodes · " + graph.edges.length + " links · drag nodes or pan · scroll to zoom";
    wrap.appendChild(statusLine);
    hostEl.appendChild(wrap);

    const ctx = canvas.getContext("2d");
    let width = Math.max(320, wrap.clientWidth || 720);
    let dpr = Math.min(window.devicePixelRatio || 1, 2);

    function resize() {
      width = Math.max(320, wrap.clientWidth || 720);
      dpr = Math.min(window.devicePixelRatio || 1, 2);
      canvas.width = Math.floor(width * dpr);
      canvas.height = Math.floor(height * dpr);
      canvas.style.width = width + "px";
      canvas.style.height = height + "px";
    }
    resize();

    // Deterministic golden-angle spiral initialization
    const nodes = graph.nodes;
    const nodeIndex = new Map(nodes.map((n, i) => [n.id, n]));
    const edges = graph.edges
      .map((e) => ({ a: nodeIndex.get(e.src), b: nodeIndex.get(e.dst), kind: e.kind, phase: e.phase }))
      .filter((e) => e.a && e.b);

    const adj = new Map(nodes.map((n) => [n.id, new Set()]));
    for (const e of edges) {
      adj.get(e.a.id).add(e.b.id);
      adj.get(e.b.id).add(e.a.id);
    }

    const golden = Math.PI * (3 - Math.sqrt(5));
    nodes.forEach((n, idx) => {
      if (centerId && n.id === centerId) {
        n.x = 0; n.y = 0;
      } else {
        const r = Math.sqrt(idx + 1) * (nodes.length < 30 ? 34 : 24);
        const theta = idx * golden;
        n.x = Math.cos(theta) * r;
        n.y = Math.sin(theta) * r;
      }
      n.vx = 0; n.vy = 0;
    });

    let camX = 0;
    let camY = 0;
    let camScale = nodes.length < 25 ? 1.05 : 0.72;
    let hovered = null;
    let selected = centerId ? nodeIndex.get(centerId) || null : null;
    let draggingNode = null;
    let panning = false;
    let dragStart = { x: 0, y: 0, camX: 0, camY: 0, moved: false };
    let energy = 1.0;
    let userPaused = reducedMotionMq.matches;
    let skippedByBrowser = false;
    let rafId = 0;
    let lastTs = performance.now();

    function syncPauseLabel() {
      pauseBtn.textContent = userPaused ? "Play motion" : "Pause motion";
    }
    syncPauseLabel();

    function stepPhysics(iterations) {
      const n = nodes.length;
      const repulse = n < 30 ? 2800 : 1850;
      const springLen = n < 30 ? 105 : 78;
      const springK = 0.032;
      const gravity = 0.008;
      const damping = 0.84;

      for (let it = 0; it < iterations; it++) {
        for (let i = 0; i < n; i++) {
          const a = nodes[i];
          for (let j = i + 1; j < n; j++) {
            const b = nodes[j];
            let dx = b.x - a.x;
            let dy = b.y - a.y;
            let d2 = dx * dx + dy * dy + 28;
            if (d2 > 140000) continue;
            const f = repulse / d2;
            const invD = 1 / Math.sqrt(d2);
            const fx = dx * invD * f;
            const fy = dy * invD * f;
            a.vx -= fx; a.vy -= fy;
            b.vx += fx; b.vy += fy;
          }
        }
        for (const e of edges) {
          const dx = e.b.x - e.a.x;
          const dy = e.b.y - e.a.y;
          const dist = Math.sqrt(dx * dx + dy * dy) || 1;
          const delta = (dist - springLen) * springK;
          const fx = (dx / dist) * delta;
          const fy = (dy / dist) * delta;
          e.a.vx += fx; e.a.vy += fy;
          e.b.vx -= fx; e.b.vy -= fy;
        }
        let maxV = 0;
        for (const nd of nodes) {
          if (nd === draggingNode) {
            nd.vx = 0; nd.vy = 0;
            continue;
          }
          nd.vx = (nd.vx - nd.x * gravity) * damping;
          nd.vy = (nd.vy - nd.y * gravity) * damping;
          const speed = Math.hypot(nd.vx, nd.vy);
          if (speed > 18) {
            nd.vx = (nd.vx / speed) * 18;
            nd.vy = (nd.vy / speed) * 18;
          }
          nd.x += nd.vx;
          nd.y += nd.vy;
          if (speed > maxV) maxV = speed;
        }
        energy = maxV;
      }
    }

    // Warm-start settle so initial render already looks organized
    stepPhysics(userPaused ? 120 : 28);

    function screenToWorld(sx, sy) {
      return {
        x: (sx - width / 2) / camScale + camX,
        y: (sy - height / 2) / camScale + camY,
      };
    }

    function nodeRadius(nd) {
      const base = nd.kind === "study" ? 8.5 : 6.0;
      const bonus = Math.min(7.5, Math.sqrt(nd.degree) * 1.9);
      return (centerId && nd.id === centerId ? base + 4 : base + bonus);
    }

    function hitTest(sx, sy) {
      const p = screenToWorld(sx, sy);
      for (let i = nodes.length - 1; i >= 0; i--) {
        const nd = nodes[i];
        const r = nodeRadius(nd) + 5 / camScale;
        if ((nd.x - p.x) ** 2 + (nd.y - p.y) ** 2 <= r * r) {
          return nd;
        }
      }
      return null;
    }

    function draw(dt) {
      const pal = themeColors();
      ctx.save();
      ctx.scale(dpr, dpr);
      ctx.fillStyle = pal.bg;
      ctx.fillRect(0, 0, width, height);

      // Subtle paper/slate dot grid
      const step = 36 * camScale;
      if (step >= 14) {
        ctx.fillStyle = pal.grid;
        const ox = ((width / 2 - camX * camScale) % step + step) % step;
        const oy = ((height / 2 - camY * camScale) % step + step) % step;
        for (let gx = ox; gx < width; gx += step) {
          for (let gy = oy; gy < height; gy += step) {
            ctx.fillRect(gx, gy, 1.5, 1.5);
          }
        }
      }

      ctx.translate(width / 2, height / 2);
      ctx.scale(camScale, camScale);
      ctx.translate(-camX, -camY);

      const focus = hovered || selected;
      const focusNbrs = focus ? adj.get(focus.id) : null;

      // Edges + gentle directional flow pulses
      for (const e of edges) {
        const isAdj = focus && (e.a === focus || e.b === focus);
        ctx.beginPath();
        ctx.moveTo(e.a.x, e.a.y);
        ctx.lineTo(e.b.x, e.b.y);
        if (focus && !isAdj) {
          ctx.strokeStyle = pal.edgeWiki;
          ctx.globalAlpha = 0.25;
          ctx.lineWidth = 0.8 / camScale;
        } else {
          ctx.globalAlpha = 1;
          ctx.strokeStyle = isAdj
            ? pal.edgeActive
            : (e.kind === "lineage" ? pal.edgeLineage : (e.kind === "study" ? pal.edgeStudy : pal.edgeWiki));
          ctx.lineWidth = (isAdj ? 2.0 : 1.1) / camScale;
        }
        ctx.stroke();

        // Gentle drifting particle along active or connected edges (never flashes)
        if (!userPaused && (!focus || isAdj)) {
          e.phase = (e.phase + dt * (isAdj ? 0.26 : 0.11)) % 1;
          const px = e.a.x + (e.b.x - e.a.x) * e.phase;
          const py = e.a.y + (e.b.y - e.a.y) * e.phase;
          ctx.beginPath();
          ctx.arc(px, py, (isAdj ? 3.0 : 1.9) / camScale, 0, Math.PI * 2);
          ctx.fillStyle = e.kind === "lineage" ? pal.pulseLineage : (e.kind === "study" ? pal.pulseStudy : pal.pulseWiki);
          ctx.globalAlpha = isAdj ? 0.9 : 0.45;
          ctx.fill();
        }
      }
      ctx.globalAlpha = 1;

      // Nodes
      for (const nd of nodes) {
        const r = nodeRadius(nd);
        const isFocus = nd === focus;
        const isNbr = focusNbrs && focusNbrs.has(nd.id);
        const dimmed = focus && !isFocus && !isNbr;

        ctx.globalAlpha = dimmed ? 0.24 : 1;
        ctx.beginPath();
        ctx.arc(nd.x, nd.y, r, 0, Math.PI * 2);
        ctx.fillStyle = pal.groups[nd.group] || pal.groups.other;
        ctx.fill();
        ctx.lineWidth = (isFocus ? 2.6 : 1.4) / camScale;
        ctx.strokeStyle = isFocus ? pal.ring : pal.nodeBorder;
        ctx.stroke();

        // Readable labels for important, hovered, selected, or zoomed nodes
        const showLabel = isFocus || isNbr || nd.degree >= 4 || nodes.length <= 32 || camScale >= 1.15;
        if (showLabel) {
          const fs = Math.max(10, Math.min(13, 11.5 / Math.sqrt(camScale)));
          ctx.font = (isFocus ? "600 " : "500 ") + fs + "px ui-sans-serif, system-ui, sans-serif";
          ctx.fillStyle = dimmed ? pal.textDim : pal.text;
          ctx.textBaseline = "middle";
          const txt = nd.label.length > 34 ? nd.label.slice(0, 32) + "…" : nd.label;
          ctx.fillText(txt, nd.x + r + 5 / camScale, nd.y);
        }
      }
      ctx.restore();
    }

    function tick(now) {
      rafId = 0;
      if (skippedByBrowser) return;
      const dt = Math.min(0.05, (now - lastTs) / 1000);
      lastTs = now;
      if (!userPaused && (energy > 0.04 || draggingNode)) {
        stepPhysics(1);
      }
      draw(dt);
      if (!userPaused) {
        rafId = requestAnimationFrame(tick);
      }
    }

    function kickRender() {
      if (skippedByBrowser) return;
      if (!rafId) {
        lastTs = performance.now();
        rafId = requestAnimationFrame(tick);
      }
    }

    pauseBtn.addEventListener("click", () => {
      userPaused = !userPaused;
      syncPauseLabel();
      if (userPaused) {
        if (rafId) { cancelAnimationFrame(rafId); rafId = 0; }
        draw(0);
      } else {
        energy = Math.max(energy, 0.3);
        kickRender();
      }
    });

    resetBtn.addEventListener("click", () => {
      camX = 0; camY = 0;
      camScale = nodes.length < 25 ? 1.05 : 0.72;
      draw(0);
    });
    zoomInBtn.addEventListener("click", () => { camScale = Math.min(3.5, camScale * 1.25); draw(0); });
    zoomOutBtn.addEventListener("click", () => { camScale = Math.max(0.25, camScale / 1.25); draw(0); });

    canvas.addEventListener("pointerdown", (ev) => {
      const rect = canvas.getBoundingClientRect();
      const sx = ev.clientX - rect.left;
      const sy = ev.clientY - rect.top;
      const hit = hitTest(sx, sy);
      canvas.setPointerCapture(ev.pointerId);
      dragStart = { x: sx, y: sy, camX, camY, moved: false };
      if (hit) {
        draggingNode = hit;
        selected = hit;
        onSelect(hit);
        energy = 1.0;
        kickRender();
      } else {
        panning = true;
      }
    });

    canvas.addEventListener("pointermove", (ev) => {
      const rect = canvas.getBoundingClientRect();
      const sx = ev.clientX - rect.left;
      const sy = ev.clientY - rect.top;
      if (draggingNode) {
        const p = screenToWorld(sx, sy);
        draggingNode.x = p.x;
        draggingNode.y = p.y;
        dragStart.moved = true;
        energy = 0.9;
        draw(0);
        kickRender();
      } else if (panning) {
        const dx = sx - dragStart.x;
        const dy = sy - dragStart.y;
        if (Math.hypot(dx, dy) > 3) dragStart.moved = true;
        camX = dragStart.camX - dx / camScale;
        camY = dragStart.camY - dy / camScale;
        draw(0);
      } else {
        const hit = hitTest(sx, sy);
        if (hit !== hovered) {
          hovered = hit;
          canvas.style.cursor = hit ? "pointer" : "grab";
          draw(0);
        }
      }
    });

    canvas.addEventListener("pointerup", (ev) => {
      const rect = canvas.getBoundingClientRect();
      const hit = hitTest(ev.clientX - rect.left, ev.clientY - rect.top);
      if (draggingNode && !dragStart.moved && hit) {
        onActivate(hit);
      }
      draggingNode = null;
      panning = false;
      try { canvas.releasePointerCapture(ev.pointerId); } catch (_) {}
    });

    canvas.addEventListener("wheel", (ev) => {
      ev.preventDefault();
      const rect = canvas.getBoundingClientRect();
      const sx = ev.clientX - rect.left;
      const sy = ev.clientY - rect.top;
      const before = screenToWorld(sx, sy);
      const factor = ev.deltaY < 0 ? 1.12 : 0.89;
      camScale = Math.max(0.22, Math.min(4.0, camScale * factor));
      const after = screenToWorld(sx, sy);
      camX += before.x - after.x;
      camY += before.y - after.y;
      draw(0);
    }, { passive: false });

    // Pause background simulation when browser skips off-screen rendering
    wrap.addEventListener("contentvisibilityautostatechange", (ev) => {
      skippedByBrowser = Boolean(ev.skipped);
      if (skippedByBrowser && rafId) {
        cancelAnimationFrame(rafId);
        rafId = 0;
      } else if (!skippedByBrowser && !userPaused) {
        kickRender();
      }
    });

    let io = null;
    if (!("contentVisibility" in document.documentElement.style) && "IntersectionObserver" in window) {
      io = new IntersectionObserver((entries) => {
        for (const entry of entries) {
          skippedByBrowser = !entry.isIntersecting;
          if (skippedByBrowser && rafId) { cancelAnimationFrame(rafId); rafId = 0; }
          else if (!skippedByBrowser && !userPaused) kickRender();
        }
      }, { rootMargin: "200px" });
      io.observe(wrap);
    }

    const ro = "ResizeObserver" in window ? new ResizeObserver(() => { resize(); draw(0); }) : null;
    if (ro) ro.observe(wrap);

    const onThemeChange = () => draw(0);
    window.addEventListener("atlas-theme-change", onThemeChange);

    draw(0);
    if (!userPaused) kickRender();

    return {
      destroy() {
        if (rafId) cancelAnimationFrame(rafId);
        if (io) io.disconnect();
        if (ro) ro.disconnect();
        window.removeEventListener("atlas-theme-change", onThemeChange);
      },
      redraw() { draw(0); },
    };
  }

  window.VioletAtlasGraph = { buildUnifiedGraph, mountGraph };
})();

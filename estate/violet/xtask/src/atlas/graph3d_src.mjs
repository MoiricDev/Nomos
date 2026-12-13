import {
  AmbientLight,
  BufferAttribute,
  BufferGeometry,
  Color,
  DirectionalLight,
  DoubleSide,
  FogExp2,
  HemisphereLight,
  Line,
  LineBasicMaterial,
  LineLoop,
  Mesh,
  MeshBasicMaterial,
  MeshStandardMaterial,
  PerspectiveCamera,
  Points,
  PointsMaterial,
  QuadraticBezierCurve3,
  Raycaster,
  RingGeometry,
  Scene,
  SphereGeometry,
  SRGBColorSpace,
  Vector2,
  Vector3,
  WebGLRenderer,
} from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";

const reducedMotionMq = window.matchMedia("(prefers-reduced-motion: reduce)");

function currentPalette() {
  const meta = document.querySelector('meta[name="color-scheme"]')?.content || "light dark";
  const isLight =
    meta === "light" ||
    (meta === "light dark" && !window.matchMedia("(prefers-color-scheme: dark)").matches);
  return isLight
    ? {
        bg: 0xf4f0e6,
        fogDensity: 0.00105,
        orbitRing: 0xc2baa8,
        moonRing: 0xd0c9b8,
        wellRing: 0xd8d1c2,
        arcWiki: 0x4f46a8,
        arcStudy: 0x1e7a48,
        arcLineage: 0xb45309,
        arcAmbient: 0xc8c0ae,
        halo: 0x4f46a8,
        particle: 0x4f46a8,
        sunCore: 0xb8732a,
        sunGlow: 0xd99b4e,
        groups: {
          root: 0xb8732a,
          projects: 0x2b5ea8,
          notes: 0x267352,
          violet: 0x5c4bb2,
          other: 0x6f7787,
          study: 0xb8621c,
        },
      }
    : {
        bg: 0x1d2027,
        fogDensity: 0.00105,
        orbitRing: 0x3b4252,
        moonRing: 0x323847,
        wellRing: 0x2b303d,
        arcWiki: 0xa59bf7,
        arcStudy: 0x6ee7b7,
        arcLineage: 0xf5c469,
        arcAmbient: 0x353c4c,
        halo: 0xa59bf7,
        particle: 0xc4b5fd,
        sunCore: 0xe6ad5c,
        sunGlow: 0xf5c469,
        groups: {
          root: 0xe6ad5c,
          projects: 0x7db3f8,
          notes: 0x6ee7b7,
          violet: 0xa59bf7,
          other: 0x8f99ad,
          study: 0xe5a454,
        },
      };
}

function supportsWebGL() {
  try {
    const c = document.createElement("canvas");
    return Boolean(c.getContext("webgl2") || c.getContext("webgl"));
  } catch (_) {
    return false;
  }
}

function hashUnit(str) {
  let h = 2166136261;
  for (let i = 0; i < str.length; i++) {
    h ^= str.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return ((h >>> 0) % 10000) / 10000;
}

function makeOrbitLoop(radiusX, radiusZ, tiltX, tiltZ, colorHex, opacity) {
  const segs = 96;
  const pts = [];
  for (let i = 0; i < segs; i++) {
    const a = (i / segs) * Math.PI * 2;
    const x = Math.cos(a) * radiusX;
    const z = Math.sin(a) * radiusZ;
    const y = Math.sin(a) * radiusX * tiltX + Math.cos(a) * radiusZ * tiltZ;
    pts.push(new Vector3(x, y, z));
  }
  const geo = new BufferGeometry().setFromPoints(pts);
  const mat = new LineBasicMaterial({ color: colorHex, transparent: true, opacity });
  return new LineLoop(geo, mat);
}

function mountGraph3D(hostEl, graph, opts) {
  if (!supportsWebGL()) {
    return window.VioletAtlasGraph.mountGraph(hostEl, graph, opts);
  }

  const height = opts.height || 560;
  const onSelect = opts.onSelect || (() => {});
  const onActivate = opts.onActivate || (() => {});
  const centerId = opts.centerId || null;

  hostEl.replaceChildren();
  const wrap = document.createElement("div");
  wrap.className = "graph-canvas-wrap graph-3d-wrap";
  wrap.style.height = height + "px";

  const labelLayer = document.createElement("div");
  labelLayer.className = "graph-labels";
  labelLayer.setAttribute("aria-hidden", "true");

  const hud = document.createElement("div");
  hud.className = "graph-hud";

  const pauseBtn = document.createElement("button");
  pauseBtn.type = "button";
  pauseBtn.className = "pill";

  const arcsBtn = document.createElement("button");
  arcsBtn.type = "button";
  arcsBtn.className = "pill";

  const orbitBtn = document.createElement("button");
  orbitBtn.type = "button";
  orbitBtn.className = "pill";

  const resetBtn = document.createElement("button");
  resetBtn.type = "button";
  resetBtn.className = "pill";
  resetBtn.textContent = "Reset view";

  hud.append(pauseBtn, arcsBtn, orbitBtn, resetBtn);

  const statusLine = document.createElement("div");
  statusLine.className = "graph-status";
  wrap.append(labelLayer, hud, statusLine);
  hostEl.appendChild(wrap);

  let width = Math.max(320, wrap.clientWidth || 720);
  let pal = currentPalette();

  const scene = new Scene();
  scene.background = new Color(pal.bg);
  scene.fog = new FogExp2(pal.bg, pal.fogDensity);

  const camera = new PerspectiveCamera(44, width / height, 1, 2600);
  const initialDist = graph.nodes.length < 30 ? 210 : 390;
  camera.position.set(0, initialDist * 0.52, initialDist * 0.92);

  let renderer;
  try {
    renderer = new WebGLRenderer({ antialias: true, powerPreference: "high-performance" });
  } catch (_) {
    return window.VioletAtlasGraph.mountGraph(hostEl, graph, opts);
  }
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
  renderer.setSize(width, height);
  renderer.outputColorSpace = SRGBColorSpace;
  renderer.domElement.className = "graph-canvas";
  renderer.domElement.setAttribute("role", "img");
  renderer.domElement.setAttribute(
    "aria-label",
    opts.ariaLabel || "Interactive Three.js orbital mass knowledge system"
  );
  wrap.insertBefore(renderer.domElement, labelLayer);

  const controls = new OrbitControls(camera, renderer.domElement);
  controls.enableDamping = true;
  controls.dampingFactor = 0.065;
  controls.minDistance = 70;
  controls.maxDistance = 1100;
  controls.maxPolarAngle = Math.PI * 0.85;

  // Soft studio observatory lighting (zero harsh specular glare)
  scene.add(new AmbientLight(0xffffff, 0.72));
  scene.add(new HemisphereLight(0xffffff, 0x7c8294, 0.56));
  const keyLight = new DirectionalLight(0xffffff, 0.9);
  keyLight.position.set(160, 260, 180);
  scene.add(keyLight);

  // Build adjacency & compute gravitational mass hierarchy: Sun -> Planets -> Moons -> Outer Belt
  const rawNodes = graph.nodes.map((n) => ({ ...n, x: 0, y: 0, z: 0 }));
  const nodeIndex = new Map(rawNodes.map((n) => [n.id, n]));
  const edges = graph.edges
    .map((e) => ({
      a: nodeIndex.get(e.src),
      b: nodeIndex.get(e.dst),
      kind: e.kind,
      phase: (e.phase || 0) % 1,
    }))
    .filter((e) => e.a && e.b);

  const adj = new Map(rawNodes.map((n) => [n.id, new Set()]));
  for (const e of edges) {
    adj.get(e.a.id).add(e.b.id);
    adj.get(e.b.id).add(e.a.id);
  }

  // Pick central gravitational anchor (explicit centerId -> Home.md -> highest degree hub)
  const sortedByMass = [...rawNodes].sort(
    (a, b) =>
      (b.id === centerId ? 1 : 0) - (a.id === centerId ? 1 : 0) ||
      (b.id === "note:Home.md" ? 1 : 0) - (a.id === "note:Home.md" ? 1 : 0) ||
      b.degree - a.degree ||
      a.id.localeCompare(b.id)
  );
  const sun = sortedByMass[0];
  const rest = sortedByMass.slice(1);

  // Primary planets: top hubs (projects / studies / high-degree notes), up to 14 well-spaced rings
  const planetCap = Math.min(14, Math.max(4, Math.ceil(rest.length * 0.14)));
  const planets = rest.slice(0, planetCap);
  const planetSet = new Set(planets.map((p) => p.id));
  const satellites = [];
  const outerBelt = [];

  for (const nd of rest.slice(planetCap)) {
    // Bind as moon to highest-mass connected planet if one exists
    let bestParent = null;
    for (const nbrId of adj.get(nd.id) || []) {
      if (planetSet.has(nbrId)) {
        const cand = nodeIndex.get(nbrId);
        if (!bestParent || cand.degree > bestParent.degree) bestParent = cand;
      }
    }
    if (bestParent) {
      satellites.push({ node: nd, parent: bestParent });
    } else {
      outerBelt.push(nd);
    }
  }

  // Assign Keplerian orbital parameters: ω ∝ r^(-3/2)
  const bodies = [];
  const orbitMeshes = [];
  const wellMeshes = [];

  // Concentric gravitational-potential contour rings on ecliptic plane
  for (const wr of [42, 85, 132, 182, 232]) {
    const ring = makeOrbitLoop(wr, wr, 0, 0, pal.wellRing, 0.28);
    ring.position.y = -18;
    scene.add(ring);
    wellMeshes.push(ring);
  }

  // Central Sun body
  sun.role = "sun";
  sun.radius = 12.5;
  sun.orbitR = 0;
  sun.ecc = 1;
  sun.tiltX = 0;
  sun.tiltZ = 0;
  sun.angle = 0;
  sun.omega = 0;
  sun.parentBody = null;
  bodies.push(sun);

  // Planets on distinct spaced Keplerian rings
  planets.forEach((p, idx) => {
    const frac = planets.length <= 1 ? 0.5 : idx / (planets.length - 1);
    const r = 56 + frac * 114;
    const ecc = 0.90 + hashUnit(p.id + "e") * 0.14;
    const tiltX = (hashUnit(p.id + "tx") - 0.5) * 0.18;
    const tiltZ = (hashUnit(p.id + "tz") - 0.5) * 0.14;
    p.role = "planet";
    p.radius = Math.min(9.4, 5.2 + Math.sqrt(p.degree) * 0.95);
    p.orbitR = r;
    p.ecc = ecc;
    p.tiltX = tiltX;
    p.tiltZ = tiltZ;
    p.angle = idx * 2.399963 + hashUnit(p.id) * 0.6;
    p.omega = 19.0 / Math.pow(r, 1.35);
    p.parentBody = sun;
    bodies.push(p);

    const loop = makeOrbitLoop(r, r * ecc, tiltX, tiltZ, pal.orbitRing, 0.48);
    scene.add(loop);
    orbitMeshes.push({ mesh: loop, kind: "planet", body: p });
  });

  // Moons orbiting their primary hub planet
  const moonCounts = new Map();
  for (const { node: m, parent } of satellites) {
    const k = moonCounts.get(parent.id) || 0;
    moonCounts.set(parent.id, k + 1);
    const rMoon = parent.radius + 9 + (k % 3) * 5.2 + Math.floor(k / 3) * 3.0;
    m.role = "moon";
    m.radius = Math.min(4.8, 2.7 + Math.sqrt(m.degree) * 0.45);
    m.orbitR = rMoon;
    m.ecc = 0.94;
    m.tiltX = (hashUnit(m.id + "mx") - 0.5) * 0.36;
    m.tiltZ = (hashUnit(m.id + "mz") - 0.5) * 0.36;
    m.angle = k * 2.399963 + hashUnit(m.id) * 1.4;
    m.omega = 7.5 / Math.pow(rMoon, 1.25);
    m.parentBody = parent;
    bodies.push(m);
  }

  // Outer asteroid/deep-field belt for unattached studies & peripheral notes
  outerBelt.forEach((b, idx) => {
    const r = 186 + (idx % 5) * 11 + hashUnit(b.id + "br") * 10;
    b.role = "belt";
    b.radius = b.kind === "study" ? 4.4 : 3.1;
    b.orbitR = r;
    b.ecc = 0.96;
    b.tiltX = (hashUnit(b.id + "bx") - 0.5) * 0.22;
    b.tiltZ = (hashUnit(b.id + "bz") - 0.5) * 0.16;
    b.angle = (idx / Math.max(1, outerBelt.length)) * Math.PI * 2 + hashUnit(b.id) * 0.25;
    b.omega = 15.0 / Math.pow(r, 1.42);
    b.parentBody = sun;
    bodies.push(b);
  });

  if (outerBelt.length > 0) {
    const beltRing = makeOrbitLoop(206, 206 * 0.96, 0.03, -0.02, pal.moonRing, 0.32);
    scene.add(beltRing);
    orbitMeshes.push({ mesh: beltRing, kind: "belt", body: null });
  }

  statusLine.textContent =
    "Three.js Orrery · 1 core · " +
    planets.length +
    " primary hubs · " +
    satellites.length +
    " orbiting satellites · " +
    outerBelt.length +
    " outer-belt bodies · hover/click for transfer arcs";

  // Create 3D celestial meshes + soft rings on high-mass planets
  const sphereGeo = new SphereGeometry(1, 24, 18);
  const saturnRingGeo = new RingGeometry(1.42, 1.92, 48);
  const pickMeshes = [];
  const saturnRings = [];

  for (const b of bodies) {
    const colorHex = b.role === "sun" ? pal.sunCore : pal.groups[b.group] || pal.groups.other;
    const mat = new MeshStandardMaterial({
      color: colorHex,
      emissive: b.role === "sun" ? pal.sunGlow : 0x000000,
      emissiveIntensity: b.role === "sun" ? 0.32 : 0,
      roughness: b.role === "sun" ? 0.3 : 0.45,
      metalness: 0.08,
      transparent: true,
      opacity: 0.96,
    });
    const mesh = new Mesh(sphereGeo, mat);
    mesh.scale.setScalar(b.radius);
    mesh.userData.node = b;
    b.mesh = mesh;
    scene.add(mesh);
    pickMeshes.push(mesh);

    // Subtle atmospheric corona around the Sun or Saturn-like ring around major hubs/studies
    if (b.role === "sun") {
      const auraMat = new MeshBasicMaterial({
        color: pal.sunGlow,
        transparent: true,
        opacity: 0.16,
        depthWrite: false,
      });
      const aura = new Mesh(sphereGeo, auraMat);
      aura.scale.setScalar(b.radius * 1.65);
      scene.add(aura);
      b.aura = aura;
    } else if (b.role === "planet" && (b.degree >= 8 || b.kind === "study")) {
      const rMat = new MeshBasicMaterial({
        color: colorHex,
        side: DoubleSide,
        transparent: true,
        opacity: 0.34,
        depthWrite: false,
      });
      const rMesh = new Mesh(saturnRingGeo, rMat);
      rMesh.scale.setScalar(b.radius);
      rMesh.rotation.x = Math.PI * 0.42;
      rMesh.rotation.y = (hashUnit(b.id) - 0.5) * 0.5;
      scene.add(rMesh);
      b.ringMesh = rMesh;
      saturnRings.push(rMesh);
    }
  }

  // Soft hover/selected halo
  const haloMat = new MeshBasicMaterial({
    color: pal.halo,
    transparent: true,
    opacity: 0.22,
    depthWrite: false,
  });
  const haloMesh = new Mesh(sphereGeo, haloMat);
  haloMesh.visible = false;
  scene.add(haloMesh);

  // Dynamic curved gravitational transfer arcs (shown on hover/selection, or all when toggled)
  const arcPool = [];
  const MAX_ARCS = 90;
  const ARC_SEGS = 22;
  const pulsePos = new Float32Array(MAX_ARCS * 3);
  const pulseGeo = new BufferGeometry();
  pulseGeo.setAttribute("position", new BufferAttribute(pulsePos, 3));
  const pulseMat = new PointsMaterial({
    color: pal.particle,
    size: 4.5,
    sizeAttenuation: true,
    transparent: true,
    opacity: 0.9,
  });
  const pulsePoints = new Points(pulseGeo, pulseMat);
  scene.add(pulsePoints);

  for (let i = 0; i < MAX_ARCS; i++) {
    const geo = new BufferGeometry();
    geo.setAttribute("position", new BufferAttribute(new Float32Array((ARC_SEGS + 1) * 3), 3));
    const mat = new LineBasicMaterial({ color: pal.arcWiki, transparent: true, opacity: 0.65 });
    const line = new Line(geo, mat);
    line.visible = false;
    scene.add(line);
    arcPool.push(line);
  }

  // Floating DOM labels (compositor translate3d)
  const labelEls = new Map();
  for (const b of bodies) {
    const el = document.createElement("div");
    el.className = "graph-label";
    el.textContent = b.label.length > 28 ? b.label.slice(0, 26) + "…" : b.label;
    labelLayer.appendChild(el);
    labelEls.set(b.id, el);
  }

  let hovered = null;
  let selected = centerId ? nodeIndex.get(centerId) || sun : null;
  let userPaused = reducedMotionMq.matches;
  let showAllArcs = false;
  let autoOrbitEnabled = !reducedMotionMq.matches;
  let skippedByBrowser = false;
  let rafId = 0;
  let lastTs = performance.now();
  let flyTarget = null;

  function syncHud() {
    pauseBtn.textContent = userPaused ? "Play orbits" : "Pause orbits";
    arcsBtn.textContent = showAllArcs ? "Focus arcs only" : "Show all arcs";
    arcsBtn.classList.toggle("active", showAllArcs);
    orbitBtn.textContent = autoOrbitEnabled ? "Stop camera" : "Orbit camera";
    orbitBtn.classList.toggle("active", autoOrbitEnabled && !userPaused);
  }
  syncHud();

  function updateBodyPositions(dt) {
    // 1) Sun stays at origin
    sun.x = 0; sun.y = 0; sun.z = 0;

    // 2) Planets & Outer Belt orbit Sun
    for (const b of bodies) {
      if (b.role === "planet" || b.role === "belt") {
        if (!userPaused) b.angle += b.omega * dt;
        const rx = b.orbitR;
        const rz = b.orbitR * b.ecc;
        b.x = Math.cos(b.angle) * rx;
        b.z = Math.sin(b.angle) * rz;
        b.y = Math.sin(b.angle) * rx * b.tiltX + Math.cos(b.angle) * rz * b.tiltZ;
      }
    }

    // 3) Moons orbit their moving parent planet
    for (const b of bodies) {
      if (b.role === "moon" && b.parentBody) {
        if (!userPaused) b.angle += b.omega * dt;
        const rx = b.orbitR;
        const rz = b.orbitR * b.ecc;
        b.x = b.parentBody.x + Math.cos(b.angle) * rx;
        b.z = b.parentBody.z + Math.sin(b.angle) * rz;
        b.y = b.parentBody.y + Math.sin(b.angle) * rx * b.tiltX + Math.cos(b.angle) * rz * b.tiltZ;
      }
    }

    const focus = hovered || selected;
    const focusNbrs = focus ? adj.get(focus.id) : null;

    for (const b of bodies) {
      b.mesh.position.set(b.x, b.y, b.z);
      const isFocus = b === focus;
      const isNbr = focusNbrs && focusNbrs.has(b.id);
      const dimmed = Boolean(focus && !isFocus && !isNbr);
      const col = b.role === "sun" ? pal.sunCore : pal.groups[b.group] || pal.groups.other;
      b.mesh.material.color.setHex(col);
      b.mesh.material.opacity = dimmed ? 0.24 : 0.96;
      b.mesh.scale.setScalar(b.radius * (isFocus ? 1.24 : 1.0));
      if (b.ringMesh) {
        b.ringMesh.position.set(b.x, b.y, b.z);
        b.ringMesh.material.color.setHex(col);
        b.ringMesh.material.opacity = dimmed ? 0.1 : 0.36;
      }
      if (b.aura) {
        b.aura.material.color.setHex(pal.sunGlow);
      }
    }

    if (focus) {
      haloMesh.visible = true;
      haloMesh.position.set(focus.x, focus.y, focus.z);
      haloMesh.scale.setScalar(focus.radius * 1.85);
      haloMat.color.setHex(pal.halo);
    } else {
      haloMesh.visible = false;
    }

    // Update curved gravitational transfer arcs for active neighborhood (or ambient top links)
    let activeEdges;
    if (focus) {
      activeEdges = edges.filter((e) => e.a === focus || e.b === focus).slice(0, MAX_ARCS);
    } else if (showAllArcs) {
      activeEdges = edges.slice(0, MAX_ARCS);
    } else {
      activeEdges = edges.filter((e) => e.a === sun || e.b === sun || e.kind === "lineage").slice(0, 28);
    }

    const p0 = new Vector3();
    const p1 = new Vector3();
    const mid = new Vector3();
    for (let i = 0; i < MAX_ARCS; i++) {
      const line = arcPool[i];
      if (i >= activeEdges.length) {
        line.visible = false;
        pulsePos[i * 3] = 1e6;
        pulsePos[i * 3 + 1] = 1e6;
        pulsePos[i * 3 + 2] = 1e6;
        continue;
      }
      const e = activeEdges[i];
      p0.set(e.a.x, e.a.y, e.a.z);
      p1.set(e.b.x, e.b.y, e.b.z);
      const dist = p0.distanceTo(p1);
      mid.addVectors(p0, p1).multiplyScalar(0.5);
      mid.y += Math.min(58, dist * 0.24 + 10);

      const curve = new QuadraticBezierCurve3(p0, mid, p1);
      const attr = line.geometry.attributes.position;
      for (let s = 0; s <= ARC_SEGS; s++) {
        const pt = curve.getPoint(s / ARC_SEGS);
        attr.setXYZ(s, pt.x, pt.y, pt.z);
      }
      attr.needsUpdate = true;

      const arcColor =
        e.kind === "lineage"
          ? pal.arcLineage
          : e.kind === "study"
            ? pal.arcStudy
            : focus
              ? pal.arcWiki
              : pal.arcAmbient;
      line.material.color.setHex(arcColor);
      line.material.opacity = focus ? 0.72 : 0.36;
      line.visible = true;

      if (!userPaused) {
        e.phase = (e.phase + dt * (focus ? 0.28 : 0.14)) % 1;
        const pp = curve.getPoint(e.phase);
        pulsePos[i * 3] = pp.x;
        pulsePos[i * 3 + 1] = pp.y;
        pulsePos[i * 3 + 2] = pp.z;
      } else {
        pulsePos[i * 3] = 1e6;
        pulsePos[i * 3 + 1] = 1e6;
        pulsePos[i * 3 + 2] = 1e6;
      }
    }
    pulseGeo.attributes.position.needsUpdate = true;
    pulsePoints.visible = !userPaused && activeEdges.length > 0;
  }

  const projVec = new Vector3();
  function syncLabels() {
    const focus = hovered || selected;
    const focusNbrs = focus ? adj.get(focus.id) : null;
    for (const b of bodies) {
      const el = labelEls.get(b.id);
      const isFocus = b === focus;
      const isNbr = focusNbrs && focusNbrs.has(b.id);
      const show = isFocus || isNbr || b.role === "sun" || b.role === "planet";
      if (!show) {
        el.style.opacity = "0";
        continue;
      }
      projVec.set(b.x, b.y + b.radius + 4, b.z).project(camera);
      if (projVec.z > 1 || projVec.z < -1) {
        el.style.opacity = "0";
        continue;
      }
      const sx = (projVec.x * 0.5 + 0.5) * width;
      const sy = (-projVec.y * 0.5 + 0.5) * height;
      if (sx < -40 || sx > width + 40 || sy < -20 || sy > height + 20) {
        el.style.opacity = "0";
        continue;
      }
      el.style.transform = `translate3d(${sx.toFixed(1)}px, ${sy.toFixed(1)}px, 0) translate(-50%, -100%)`;
      el.style.opacity = isFocus ? "1" : isNbr ? "0.94" : b.role === "sun" ? "0.96" : "0.78";
      el.classList.toggle("is-focus", isFocus);
    }
  }

  const raycaster = new Raycaster();
  const pointer = new Vector2();
  let downPos = { x: 0, y: 0 };

  function pickAt(clientX, clientY) {
    const rect = renderer.domElement.getBoundingClientRect();
    pointer.x = ((clientX - rect.left) / rect.width) * 2 - 1;
    pointer.y = -((clientY - rect.top) / rect.height) * 2 + 1;
    raycaster.setFromCamera(pointer, camera);
    const hits = raycaster.intersectObjects(pickMeshes, false);
    return hits.length ? hits[0].object.userData.node : null;
  }

  renderer.domElement.addEventListener("pointermove", (ev) => {
    const hit = pickAt(ev.clientX, ev.clientY);
    if (hit !== hovered) {
      hovered = hit;
      renderer.domElement.style.cursor = hit ? "pointer" : "grab";
      if (userPaused) {
        updateBodyPositions(0);
        renderer.render(scene, camera);
        syncLabels();
      }
    }
  });

  renderer.domElement.addEventListener("pointerdown", (ev) => {
    downPos = { x: ev.clientX, y: ev.clientY };
    flyTarget = null;
  });

  renderer.domElement.addEventListener("pointerup", (ev) => {
    if (Math.hypot(ev.clientX - downPos.x, ev.clientY - downPos.y) > 5) return;
    const hit = pickAt(ev.clientX, ev.clientY);
    if (hit) {
      selected = hit;
      onSelect(hit);
      onActivate(hit);
      if (reducedMotionMq.matches || userPaused) {
        controls.target.set(hit.x, hit.y, hit.z);
        controls.update();
        updateBodyPositions(0);
        renderer.render(scene, camera);
        syncLabels();
      } else {
        flyTarget = hit;
      }
    }
  });

  function renderOnce(dt) {
    updateBodyPositions(dt);
    if (flyTarget) {
      const targetPos = new Vector3(flyTarget.x, flyTarget.y, flyTarget.z);
      controls.target.lerp(targetPos, 0.08);
      if (controls.target.distanceTo(targetPos) < 1.2) {
        flyTarget = null;
      }
    }
    controls.autoRotate = !userPaused && autoOrbitEnabled;
    controls.autoRotateSpeed = 0.35;
    controls.update();
    renderer.render(scene, camera);
    syncLabels();
  }

  function tick(now) {
    rafId = 0;
    if (skippedByBrowser) return;
    const dt = Math.min(0.05, (now - lastTs) / 1000);
    lastTs = now;
    renderOnce(dt);
    if (!userPaused) {
      rafId = requestAnimationFrame(tick);
    }
  }

  function kick() {
    if (skippedByBrowser) return;
    if (!rafId) {
      lastTs = performance.now();
      rafId = requestAnimationFrame(tick);
    }
  }

  controls.addEventListener("change", () => {
    if (userPaused) {
      renderer.render(scene, camera);
      syncLabels();
    }
  });

  pauseBtn.addEventListener("click", () => {
    userPaused = !userPaused;
    syncHud();
    if (userPaused) {
      if (rafId) { cancelAnimationFrame(rafId); rafId = 0; }
      renderOnce(0);
    } else {
      kick();
    }
  });

  arcsBtn.addEventListener("click", () => {
    showAllArcs = !showAllArcs;
    syncHud();
    renderOnce(0);
  });

  orbitBtn.addEventListener("click", () => {
    autoOrbitEnabled = !autoOrbitEnabled;
    syncHud();
    if (!userPaused) kick();
  });

  resetBtn.addEventListener("click", () => {
    flyTarget = null;
    selected = null;
    controls.target.set(0, 0, 0);
    camera.position.set(0, initialDist * 0.52, initialDist * 0.92);
    controls.update();
    renderOnce(0);
  });

  const onThemeChange = () => {
    pal = currentPalette();
    scene.background = new Color(pal.bg);
    scene.fog = new FogExp2(pal.bg, pal.fogDensity);
    pulseMat.color.setHex(pal.particle);
    haloMat.color.setHex(pal.halo);
    for (const o of orbitMeshes) {
      o.mesh.material.color.setHex(o.kind === "belt" ? pal.moonRing : pal.orbitRing);
    }
    for (const w of wellMeshes) {
      w.material.color.setHex(pal.wellRing);
    }
    renderOnce(0);
  };
  window.addEventListener("atlas-theme-change", onThemeChange);

  wrap.addEventListener("contentvisibilityautostatechange", (ev) => {
    skippedByBrowser = Boolean(ev.skipped);
    if (skippedByBrowser && rafId) {
      cancelAnimationFrame(rafId);
      rafId = 0;
    } else if (!skippedByBrowser && !userPaused) {
      kick();
    }
  });

  let io = null;
  if (!("contentVisibility" in document.documentElement.style) && "IntersectionObserver" in window) {
    io = new IntersectionObserver((entries) => {
      for (const entry of entries) {
        skippedByBrowser = !entry.isIntersecting;
        if (skippedByBrowser && rafId) { cancelAnimationFrame(rafId); rafId = 0; }
        else if (!skippedByBrowser && !userPaused) kick();
      }
    }, { rootMargin: "200px" });
    io.observe(wrap);
  }

  const ro = "ResizeObserver" in window
    ? new ResizeObserver(() => {
        width = Math.max(320, wrap.clientWidth || 720);
        camera.aspect = width / height;
        camera.updateProjectionMatrix();
        renderer.setSize(width, height);
        renderOnce(0);
      })
    : null;
  if (ro) ro.observe(wrap);

  renderOnce(0);
  if (!userPaused) kick();

  return {
    destroy() {
      if (rafId) cancelAnimationFrame(rafId);
      if (io) io.disconnect();
      if (ro) ro.disconnect();
      window.removeEventListener("atlas-theme-change", onThemeChange);
      controls.dispose();
      sphereGeo.dispose();
      saturnRingGeo.dispose();
      pulseGeo.dispose();
      for (const l of arcPool) { l.geometry.dispose(); l.material.dispose(); }
      for (const o of orbitMeshes) { o.mesh.geometry.dispose(); o.mesh.material.dispose(); }
      for (const w of wellMeshes) { w.geometry.dispose(); w.material.dispose(); }
      for (const r of saturnRings) { r.material.dispose(); }
      for (const b of bodies) {
        b.mesh.material.dispose();
        if (b.aura) b.aura.material.dispose();
      }
      renderer.dispose();
    },
    redraw() { renderOnce(0); },
  };
}

window.VioletAtlasGraph3D = { mountGraph3D, supportsWebGL };

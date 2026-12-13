"""Generate paired PushT scenes and keyless inputs with the original simulator."""
import argparse
import base64
import hashlib
from io import BytesIO
import json
import math
from pathlib import Path
import subprocess
import sys
import time

import cv2
import numpy as np
from PIL import Image
from shapely import affinity
from shapely.geometry import Point, Polygon
from shapely.ops import nearest_points, unary_union

ATLAS = Path(__file__).resolve().parents[2] / "capability-atlas" / "latent"
sys.path.insert(0, str(ATLAS))
from simulator import load_push

EXTENT = 512
SIZE = 224
COLORS = {"agent": (65, 105, 225), "block": (119, 136, 153)}
STYLE_COLORS = {"agent": (48, 145, 137), "block": (201, 96, 59)}
TEE = [(-60, 0), (60, 0), (60, 30), (15, 30), (15, 120),
       (-15, 120), (-15, 30), (-60, 30)]
STARTS = {"qualification": range(430990, 430992),
          "development": range(431000, 431016), "held": range(431100, 431132)}


def polygon(state):
    """The T's filled union at an explicitly specified origin and angle."""
    x, y, angle = state
    return affinity.translate(affinity.rotate(Polygon(TEE), angle, origin=(0, 0),
                                              use_radians=True), xoff=x, yoff=y)


def official_shape(body):
    # Join shared rectangle edges in body coordinates before applying the
    # floating-point transform, which can otherwise separate coincident edges.
    local = unary_union([Polygon([tuple(v) for v in shape.get_vertices()]) for shape in body.shapes])
    basis = body.rotation_vector
    origin = body.local_to_world((0, 0))
    if local.geom_type != "Polygon":
        raise ValueError("PushT body no longer has one connected silhouette")
    return affinity.affine_transform(local, [basis.x, -basis.y, basis.y, basis.x, origin.x, origin.y])


def start(seed, held):
    item = seed - (431100 if held else 431000)
    heading = (item % 4) * math.pi / 2 + (math.pi / 4 if held else 0)
    orientation = (((item // 4) % 8) * (math.pi / 4)
                   + (math.pi / 8 if held else 0)) % (2 * math.pi)
    outward = np.array([math.cos(heading), math.sin(heading)])
    inward = -outward
    tangent = np.array([-inward[1], inward[0]])
    block = np.array([253 + (item % 3 - 1) * 9, 257 + ((item // 3) % 3 - 1) * 12])
    shape = polygon([*block, orientation])
    for radius in range(22, 200):
        pusher = block + radius * outward
        if shape.distance(Point(pusher)) >= 66:
            break
    else:
        raise ValueError("could not place pusher")
    if np.any((pusher < 50) | (pusher > 450)):
        raise ValueError("start outside the origin envelope")
    sign = -1 if item % 2 == 0 else 1
    goal = np.array([*(block + inward * (22 + item % 3 * 6) + tangent * sign * 8),
                     orientation + sign * 0.16])
    state = np.array([*pusher, *block, orientation, 0, 0], dtype=float)
    past = np.tile(inward * 0.045, (10, 1))
    first, second = inward * 0.09, tangent * 0.075
    plans = np.array([
        np.tile(inward * 0.12, (40, 1)),
        np.vstack([np.tile(first + second, (20, 1)), np.tile(first - second, (20, 1))]),
        np.vstack([np.tile(first - second, (20, 1)), np.tile(first + second, (20, 1))]),
        np.vstack([np.tile(outward * 0.07, (20, 1)), np.tile(tangent * 0.06, (20, 1))]),
    ])
    return state, goal, past, plans


def reflect(state, goal, past, plans):
    state, goal, past, plans = (x.copy() for x in (state, goal, past, plans))
    state[[0, 2]] = EXTENT - 1 - state[[0, 2]]
    goal[0] = EXTENT - 1 - goal[0]
    state[4:6] *= -1
    goal[2] *= -1
    past[:, 0] *= -1
    plans[:, :, 0] *= -1
    return state, goal, past, plans


def image(frame):
    payload = BytesIO()
    Image.fromarray(frame, mode="RGB").save(payload, format="PNG")
    return base64.b64encode(payload.getvalue()).decode("ascii")


def decoded_image(encoded):
    with Image.open(BytesIO(base64.b64decode(encoded, validate=True))) as pixels:
        return np.array(pixels)


def geometry(frame, role, palette=COLORS):
    pixels = frame.astype(np.int16)
    distances = np.abs(pixels - np.array(palette[role])).max(axis=2)
    mask = (distances <= 18).astype(np.uint8)
    contours, _ = cv2.findContours(mask, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_SIMPLE)
    if not contours:
        raise ValueError(f"{role} shape is unreadable")
    outline = max(contours, key=cv2.contourArea)
    if cv2.contourArea(outline) < (60 if role == "agent" else 600):
        raise ValueError(f"{role} shape is incomplete")
    shape = Polygon(outline[:, 0, :].astype(float)).buffer(0)
    if shape.geom_type != "Polygon" or not shape.is_valid:
        raise ValueError(f"{role} silhouette is ambiguous")
    return shape


def measured_scene(frame, goal=False, palette=COLORS):
    block = geometry(frame, "block", palette)
    agent = None if goal else geometry(frame, "agent", palette)
    return block, agent


def svg_view(scene, mode):
    def shape(points, color):
        xy = " ".join(f"{x:.3f},{y:.3f}" for x, y in points)
        return f'<polygon points="{xy}" fill="{color}"/>'
    block, agent = scene
    # OpenCV contours describe pixel centers. Restore the half-pixel edge
    # before vector rasterization so the views do not erode both bodies.
    block = affinity.translate(block.buffer(0.5), xoff=0.5, yoff=0.5)
    agent = affinity.translate(agent.buffer(0.5), xoff=0.5, yoff=0.5) if agent is not None else None
    if mode == "style":
        shapes = [shape(block.exterior.coords, "#c9603b")]
        if agent is not None:
            shapes.insert(0, shape(agent.exterior.coords, "#309189"))
        background, walls = "#f5f4e9", "#a3a3a3"
    else:
        shapes = [shape(block.exterior.coords, "#778899")]
        if agent is not None:
            shapes.append(shape(agent.exterior.coords, "#4169e1"))
        background, walls = "#ffffff", "#919191"
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{SIZE}" height="{SIZE}" '
        f'viewBox="0 0 {SIZE} {SIZE}"><rect width="{SIZE}" height="{SIZE}" '
        f'fill="{background}"/><rect x="2.2" y="2.2" width="219.6" height="219.6" '
        f'fill="none" stroke="{walls}" stroke-width="1"/>{"".join(shapes)}</svg>'
    )


def rasterize(svg):
    process = subprocess.run(["magick", "-limit", "thread", "1", "svg:-", "PNG24:-"],
                             input=svg.encode(), capture_output=True, check=True, timeout=15)
    with Image.open(BytesIO(process.stdout)) as rendered:
        if rendered.mode != "RGB" or rendered.size != (SIZE, SIZE):
            raise ValueError("renderer did not output pinned RGB geometry")
    return base64.b64encode(process.stdout).decode("ascii")


def reset(factory, seed, state, goal):
    # Keep the simulator's own pose target out of the input overlay. The
    # independent scorer chooses terminal block IoU, regardless of reward.
    env = factory(with_target=False)
    actual, _ = env.reset(seed=seed, options={"state": state, "goal_state": state})
    if not np.allclose(actual["state"][:4], state[:4], atol=1e-6):
        raise ValueError("reset starts in contact or shifted the requested initial positions")
    if not np.isfinite(goal).all():
        raise ValueError("nonfinite goal")
    return env


def simulate(factory, seed, state, goal, past, actions):
    started = time.perf_counter()
    env = reset(factory, seed, state, goal)
    try:
        results = [env.render()]
        for i, action in enumerate(past, start=1):
            obs, _, _, truncated, _ = env.step(action)
            if truncated or not np.isfinite(obs["state"]).all():
                raise ValueError("invalid observed prefix")
            if i % 5 == 0:
                results.append(env.render())
        beginning = official_shape(env.block)
        agent = tuple(env.agent.position)
        contacts = 0
        for action in actions:
            obs, _, _, truncated, info = env.step(action)
            if truncated or not np.isfinite(obs["state"]).all():
                raise ValueError("invalid branch state")
            contacts += int(info["n_contacts"] > 0)
        terminal = official_shape(env.block)
        return {"history": results, "start": beginning, "agent": agent,
                "final": terminal, "state": obs["state"].tolist(),
                "contacts": contacts, "seconds": time.perf_counter() - started}
    finally:
        env.close()


def goal_image(factory, seed, goal):
    env = factory(with_target=False)
    try:
        state = [64, 64, *goal, 0, 0]
        env.reset(seed=seed, options={"state": state, "goal_state": state})
        external = official_shape(env.block)
        if external.symmetric_difference(polygon(goal)).area > 1e-6:
            raise ValueError("staged target does not match requested pose")
        env.agent.position = (-100, -100)
        return env.render(), external
    finally:
        env.close()


def contact_heuristic(block, agent, radius, past, actions, goal):
    """Compare predicted silhouettes after approximate rigid contact."""
    # Integrate the published free-space PD controller but approximate contact
    # using visible silhouette normals. No physics solver is queried here.
    velocity = np.zeros(2)
    position = np.zeros(2)

    def move(action, position, velocity):
        target = position + action * (100 * SIZE / EXTENT)
        for _ in range(10):
            velocity = velocity + ((target - position) * 100 - 20 * velocity) * 0.01
            position = position + velocity * 0.01
        return position, velocity

    for action in past:
        position, velocity = move(action, position, velocity)
    position = np.array(agent, dtype=float)
    for action in actions:
        following, velocity = move(action, position, velocity)
        position, previous = np.clip(following, radius + 2, SIZE - radius - 3), position
        movement = position - previous
        neighbor = Point(position)
        gap = block.exterior.distance(neighbor)
        if gap >= radius and not block.covers(neighbor):
            continue
        contact = np.array(nearest_points(block.exterior, neighbor)[0].coords[0])
        normal = contact - position
        norm = np.linalg.norm(normal)
        if norm < 1e-9:
            continue
        normal = normal / norm
        impulse = normal * np.clip(np.dot(movement, normal), 0, np.linalg.norm(movement))
        center = np.array(block.centroid.coords[0])
        arm = contact - center
        cross = arm[0] * impulse[1] - arm[1] * impulse[0]
        angle = np.clip(cross / max(30.0, block.area * 0.36), -0.09, 0.09)
        block = affinity.translate(affinity.rotate(block, angle, origin="centroid",
                                                   use_radians=True), *impulse[:2])
    return iou(block, goal)


def iou(a, b):
    return a.intersection(b).area / a.union(b).area


def heuristic_inputs(scene):
    block, agent = scene
    (cx, cy), radius = cv2.minEnclosingCircle(
        np.array(agent.exterior.coords, dtype=np.float32))
    return block, (cx, cy), radius


def checked_branches(factory, seed, settings):
    state, goal, past, plans = settings
    if plans.shape != (4, 40, 2) or not np.isfinite(plans).all() or np.abs(plans).max() > 1:
        raise ValueError("illegal action plan")
    goal_frame, goal_shape = goal_image(factory, seed, goal)
    traces = [simulate(factory, seed, state, goal, past, actions) for actions in plans]
    first = traces[0]
    for trace in traces[1:]:
        if trace["agent"] != first["agent"] or not trace["start"].equals_exact(first["start"], 0):
            raise ValueError("common branch state mismatch")
        if not all(np.array_equal(a, b) for a, b in zip(first["history"], trace["history"], strict=True)):
            raise ValueError("common branch pixel mismatch")
    return first, goal_frame, goal_shape, traces


def row_set(factory, seed, settings, modes, center, std):
    started = time.perf_counter()
    state, goal, past, plans = settings
    first, native_goal, goal_shape, traces = checked_branches(factory, seed, settings)
    native = [*first["history"], native_goal]
    visible = [measured_scene(frame, goal=i == 3) for i, frame in enumerate(native)]
    pixel = heuristic_inputs(visible[2])
    start_polygon = affinity.scale(first["start"], SIZE / EXTENT, SIZE / EXTENT, origin=(0, 0))
    goal_polygon = affinity.scale(goal_shape, SIZE / EXTENT, SIZE / EXTENT, origin=(0, 0))
    exact_agent = np.array(first["agent"]) * (SIZE / EXTENT)
    # PushT-v1 circle points are fit from pixels for both heuristic arms.
    true_input = (start_polygon, exact_agent, pixel[2])
    labels = {"seed": seed, "goal_pose": goal.tolist(),
              "initial_block_wkb": first["start"].wkb_hex, "goal_block_wkb": goal_shape.wkb_hex,
              "initial_iou": iou(first["start"], goal_shape),
              "branches": [{"terminal": trace["state"], "contacts": trace["contacts"],
                            "moved_pixels": float(trace["final"].centroid.distance(first["start"].centroid)),
                            "iou": iou(trace["final"], goal_shape), "seconds": trace["seconds"],
                            "terminal_block_wkb": trace["final"].wkb_hex}
                           for trace in traces],
              "geometry_scores": [contact_heuristic(*true_input, past, actions, goal_polygon) for actions in plans]}
    labels["exact_search_seconds"] = sum(trace["seconds"] for trace in traces)
    rows, visual_rows = [], []
    labels["pixel_scores"] = {}
    for mode in modes:
        selected = "style" if mode == "svg-style" else "base"
        rendered = mode not in {"native", "native-mirror"}
        before = time.perf_counter()
        svg = [svg_view(scene, selected) for scene in visible] if rendered else None
        encoded = [rasterize(value) for value in svg] if svg else [image(frame) for frame in native]
        render_seconds = time.perf_counter() - before
        palette = STYLE_COLORS if mode == "svg-style" else COLORS
        scorer_started = time.perf_counter()
        input_scene = measured_scene(decoded_image(encoded[2]), palette=palette)
        input_goal = measured_scene(decoded_image(encoded[3]), goal=True, palette=palette)
        labels["pixel_scores"][mode] = [contact_heuristic(*heuristic_inputs(input_scene), past,
                                                          actions, input_goal[0]) for actions in plans]
        heuristic_seconds = time.perf_counter() - scorer_started
        measured = [measured_scene(decoded_image(payload), goal=index == 3, palette=palette)
                    for index, payload in enumerate(encoded)]
        overlap = min(iou(a, b) for native_parts, test_parts in zip(visible, measured, strict=True)
                      for a, b in zip(native_parts, test_parts, strict=True) if a is not None)
        if overlap < 0.9:
            raise ValueError(f"raster geometry continuity failed for case {seed}:{mode}: {overlap}")
        identifier = f"{seed}:{mode}"
        rows.append({"id": identifier, "history": encoded[:3], "goal": encoded[3],
                     "past_actions": ((past - center) / std).reshape(2, 10).tolist(),
                     "plans": ((plans - center) / std).reshape(4, 8, 10).tolist()})
        visual_rows.append({"id": identifier, "renderer_seconds": render_seconds, "heuristic_seconds": heuristic_seconds,
                            "raster_iou_min": overlap, "svg": svg})
    labels["total_preparation_seconds"] = time.perf_counter() - started
    return rows, visual_rows, labels


def qualification(factory):
    answers = []
    for seed in STARTS["qualification"]:
        settings = start(seed, False)
        reference, target, _, first = checked_branches(factory, seed, settings)
        repeat = simulate(factory, seed, settings[0], settings[1], settings[2], settings[3][0])
        if (first[0]["state"] != repeat["state"]
                or not first[0]["final"].equals_exact(repeat["final"], 0)
                or any(not np.array_equal(a, b) for a, b in zip(reference["history"], repeat["history"], strict=True))):
            raise ValueError("cold repeat diverged")
        inputs = [*reference["history"], target]
        overlaps = {mode: [] for mode in ("base", "style")}
        for index, image in enumerate(inputs):
            scene = measured_scene(image, goal=index == 3)
            for mode, values in overlaps.items():
                palette = STYLE_COLORS if mode == "style" else COLORS
                decoded = decoded_image(rasterize(svg_view(scene, mode)))
                comparison = measured_scene(decoded, goal=index == 3, palette=palette)
                for original, rendered in zip(scene, comparison, strict=True):
                    if original is not None:
                        values.append(iou(original, rendered))
        if any(min(values) < 0.9 for values in overlaps.values()):
            raise ValueError(f"raster view failed silhouette parity: {overlaps!r}")
        invalid = settings[3].copy()
        invalid[0, 0, 0] = 1.01
        try:
            checked_branches(factory, seed, (*settings[:3], invalid))
        except ValueError as error:
            if str(error) != "illegal action plan":
                raise
        else:
            raise ValueError("out-of-range action was accepted")
        answers.append({"seed": seed, "source": "PushT-v1", "cold_replay_exact": True,
                        "illegal_action_rejected": True, "raster_iou_min":
                        {mode: min(values) for mode, values in overlaps.items()}})
    return answers


def write(path, values):
    with path.open("x") as output:
        for value in values:
            print(json.dumps(value, allow_nan=False, separators=(",", ":"), sort_keys=True), file=output)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("normalization", type=Path)
    parser.add_argument("archive", type=Path)
    parser.add_argument("roster", choices=tuple(STARTS))
    args = parser.parse_args()
    factory = load_push(args.source)
    if args.roster == "qualification":
        write(args.archive / "qualification.jsonl", qualification(factory))
        return
    normalization = json.loads(args.normalization.read_text())["pusht_normalization"]
    center = np.array(normalization["action_mean"])
    std = np.array(normalization["action_std_ddof_1"])
    rows, views, keys = [], [], []
    for seed in STARTS[args.roster]:
        given = start(seed, args.roster == "held")
        main = row_set(factory, seed, given, ["native", "svg", "svg-style"], center, std)
        mirror = row_set(factory, seed, reflect(*given), ["native-mirror", "svg-mirror"], center, std)
        for artifact in (main, mirror):
            rows.extend(artifact[0])
            views.extend(artifact[1])
        keys.append({"seed": seed, "original": main[2], "mirror": mirror[2]})
    write(args.archive / "candidate.jsonl", rows)
    write(args.archive / "views.jsonl", views)
    write(args.archive / "oracle.jsonl", keys)
    write(args.archive / "projections.jsonl", [{
        "roster": args.roster, "rows": len(rows), "seeds": len(keys),
        "sha256": {name: digest(args.archive / name)
                   for name in ("candidate.jsonl", "views.jsonl", "oracle.jsonl")},
    }])


if __name__ == "__main__":
    main()

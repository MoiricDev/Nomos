"""Read and reconcile the seven files in Violet's original Drive snapshot."""
from collections import Counter
from graphlib import TopologicalSorter
from hashlib import sha256
import json
from pathlib import Path
from posixpath import join, normpath
import re
from xml.etree import ElementTree as ET
from zipfile import ZipFile

SOURCE = Path(__file__).resolve().parents[1] / "source"
NAMES = {
    "post-ar-experiment-plan.md": "Post-AR Experiment Plan.md",
    "post-ar-kb.json": "Post-AR Knowledge Graph.json",
    "post-ar-kb.graphml": "Post-AR Knowledge Graph.graphml",
    "post-ar-nodes.jsonl": "Post-AR Nodes.jsonl",
    "post-ar-edges.jsonl": "Post-AR Edges.jsonl",
    "post-ar-knowledge-graph.xlsx": "Post-AR Research Knowledge Graph.xlsx",
}
SHEETS = {
    "NODES": "nodes", "EDGES": "edges", "CLAIMS": "claims",
    "EXPERIMENTS": "experiments", "ROADMAP": "roadmap", "HARDWARE": "hardware",
    "DECISIONS": "decisions", "SOURCES": "source_registry",
}
DETAIL_TYPES = {
    "claims": "Claim", "experiments": "Experiment", "roadmap": "WorkPackage",
    "hardware": "HardwareConstraint", "decisions": "Decision", "source_registry": "Source",
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def by_id(rows):
    result = {row["id"]: row for row in rows}
    require(len(result) == len(rows), "Duplicate record ID")
    return result


def references(value):
    return [] if value in (None, "", "none") else value.split(";")


def validate_workbook(graph, source=SOURCE):
    with ZipFile(Path(source) / NAMES["post-ar-knowledge-graph.xlsx"]) as book:
        def xml(path):
            return ET.fromstring(book.read(path))

        strings = ["".join(s.itertext()) for s in xml("xl/sharedStrings.xml")]
        targets = {rel.get("Id"): rel.get("Target") for rel in xml("xl/_rels/workbook.xml.rels")}
        sheets = xml("xl/workbook.xml").findall(".//{*}sheet")
        require({s.get("name") for s in sheets} == {"OVERVIEW", *SHEETS}, "Workbook tab mismatch")
        for sheet in sheets:
            name = sheet.get("name")
            target = targets[sheet.get("{http://schemas.openxmlformats.org/officeDocument/2006/relationships}id")]
            path = normpath(join("xl", target)).lstrip("/")
            rows = []
            for row in xml(path).findall(".//{*}sheetData/{*}row"):
                values = {}
                for cell in row:
                    require(cell.find("{*}f") is None, f"Unexpected formula in {name}")
                    value = cell.findtext("{*}v")
                    if cell.get("t") == "s":
                        value = strings[int(value)]
                    column = re.fullmatch(r"([A-Z]+)\d+", cell.get("r")).group(1)
                    values[column] = value or None
                rows.append(values)
            headers, *body = rows
            if name == "OVERVIEW":
                overview = {r["A"]: r["B"] for r in body}
                for label in ("Nodes", "Edges", "Experiments"):
                    require(int(overview[label]) == len(graph[label.lower()]), f"Workbook {label} count")
                continue
            records = graph[SHEETS[name]]
            actual = [{field: row.get(column) for column, field in headers.items()} for row in body]
            expected = [{k: None if v is None else str(v) for k, v in r.items()} for r in records]
            require(by_id(actual) == by_id(expected), f"Workbook detail mismatch in {name}")


def reconcile(source=SOURCE):
    src = Path(source)
    manifest = json.loads((src / "Post-AR Manifest.json").read_text())
    require(manifest["files"].keys() == NAMES.keys(), "Manifest membership mismatch")
    for key, filename in NAMES.items():
        data = (src / filename).read_bytes()
        require(manifest["files"][key] == {"bytes": len(data), "sha256": sha256(data).hexdigest()},
                f"Digest or size mismatch in {filename}")
    graph = json.loads((src / NAMES["post-ar-kb.json"]).read_text())
    for name, count in manifest["counts"].items():
        require(len(graph["source_registry" if name == "sources" else name]) == count, f"Count for {name}")
    nodes, edges = by_id(graph["nodes"]), by_id(graph["edges"])
    require(nodes.keys().isdisjoint(edges), "Overlapping node and edge IDs")
    for name in ("nodes", "edges"):
        lines = (src / NAMES[f"post-ar-{name}.jsonl"]).read_text().splitlines()
        require(by_id([json.loads(line) for line in lines]) == by_id(graph[name]), f"{name} JSONL mismatch")
    xml_graph = ET.parse(src / NAMES["post-ar-kb.graphml"]).find("{*}graph")
    require(xml_graph.get("edgedefault") == "directed", "GraphML direction mismatch")
    for tag in ("node", "edge"):
        projected = [element.attrib | {d.get("key"): d.text for d in element.findall("{*}data")}
                     for element in xml_graph.findall("{*}" + tag)]
        expected = [{k: v for k, v in r.items() if v is not None} for r in graph[tag + "s"]]
        require(by_id(projected) == by_id(expected), f"{tag} GraphML mismatch")
    validate_workbook(graph, src)
    for name, kind in DETAIL_TYPES.items():
        require(by_id(graph[name]).keys() == {i for i in nodes if nodes[i]["type"] == kind},
                f"Detail rows do not match {kind} nodes")
    for edge in edges.values():
        require(edge["source"] in nodes and edge["target"] in nodes, f"Dangling edge {edge['id']}")
    registry = by_id(graph["source_registry"])
    for record in [*nodes.values(), *edges.values(), *graph["claims"], *graph["hardware"]]:
        if record.get("type") == "Source":
            require(record["source_ids"] == registry[record["id"]]["url"], f"Source URL {record['id']}")
        else:
            require(set(references(record["source_ids"])) <= registry.keys(), f"Unknown citation {record['id']}")
    for claim in graph["claims"]:
        node = nodes[claim["id"]]
        require((node["epistemic"], node["summary"], node["title"]) ==
                (claim["verdict"], claim["assessment"], claim["statement"]), f"Claim meaning {claim['id']}")
        supporting = [e["source"] for e in edges.values()
                      if e["target"] == claim["id"] and e["predicate"] == "evidence_for_assessment"]
        require(Counter(supporting) == Counter(references(claim["source_ids"])), f"Claim citations {claim['id']}")
    dependency_sets = {}
    for table in ("experiments", "roadmap"):
        deps = {r["id"]: references(r["dependencies"]) for r in graph[table]}
        for record, required in deps.items():
            targets = [e["target"] for e in edges.values() if e["source"] == record and e["predicate"] == "requires"]
            require(Counter(targets) == Counter(required) and set(required) <= deps.keys(), f"Prerequisites {record}")
        list(TopologicalSorter(deps).static_order())
        dependency_sets[table] = deps
    plan = (src / NAMES["post-ar-experiment-plan.md"]).read_text()
    cards = re.findall(r"^### (X-\d+) [^\n]+\n\n[^\n]+\*\*Dependencies:\*\* `([^`]+)`", plan, re.M)
    work = re.findall(r"^### (W-\d+) [^\n]+\n[^\n]+\n\*\*Prerequisite:\*\* ([^.]+)\.", plan, re.M)
    for table, rows in (("experiments", cards), ("roadmap", work)):
        deps = {key: references(value) for key, value in rows}
        require(len(deps) == len(rows) and deps == dependency_sets[table], f"Markdown {table} mismatch")
    return graph

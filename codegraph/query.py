#!/usr/bin/env python3
"""Zero-dependency query helper for codegraph/graph.json."""
import json
import sys
from collections import defaultdict
from pathlib import Path

GRAPH_PATH = Path(__file__).parent / "graph.json"

def load():
    return json.loads(GRAPH_PATH.read_text(encoding="utf-8"))

def main():
    if len(sys.argv) < 2:
        print("Usage: python3 codegraph/query.py <summary|deps|find|callers|blast> [arg]")
        sys.exit(1)
    cmd = sys.argv[1]
    arg = sys.argv[2] if len(sys.argv) > 2 else ""
    g = load()
    syms = {s["id"]: s for s in g["nodes"]["symbols"]}
    crates = {c["name"]: c for c in g["nodes"]["crates"]}
    call_edges = [e for e in g["edges"] if e["type"] == "calls"]

    if cmd == "summary":
        print(json.dumps(g["stats"], indent=2))
    elif cmd == "deps":
        if arg not in crates:
            print(f"Unknown crate: {arg}. Available: {', '.join(sorted(crates))}")
            sys.exit(1)
        c = crates[arg]
        rev = [n for n, d in crates.items() if arg in d["workspace_deps"]]
        print(f"Crate: {arg} ({c['path']})")
        print(f"Depends on (workspace): {', '.join(c['workspace_deps']) or 'none'}")
        print(f"Used by (workspace): {', '.join(sorted(rev)) or 'none'}")
        print(f"External deps: {', '.join(c['external_deps']) or 'none'}")
    elif cmd == "find":
        matches = [s for s in g["nodes"]["symbols"] if arg.lower() in s["qualified"].lower() or arg.lower() in s["name"].lower()]
        for s in matches[:40]:
            print(f"{s['kind']:6s} {s['visibility']:10s} {s['qualified']}  ({s['file']}:{s['line']})")
        print(f"Total matches: {len(matches)}")
    elif cmd == "callers":
        targets = {s["id"] for s in g["nodes"]["symbols"] if s["name"] == arg or arg.lower() in s["qualified"].lower()}
        hits = [e for e in call_edges if e["target"] in targets]
        for e in hits[:50]:
            src = syms.get(e["source"], {})
            dst = syms.get(e["target"], {})
            print(f"{src.get('file')}:{src.get('line')} {src.get('qualified')} -> {dst.get('qualified')} [{e.get('confidence')}]")
        print(f"Total caller edges: {len(hits)}")
    elif cmd == "blast":
        seed_syms = {s["id"] for s in g["nodes"]["symbols"] if arg.lower() in s["file"].lower() or arg.lower() in s["qualified"].lower()}
        rev = defaultdict(set)
        for e in call_edges:
            rev[e["target"]].add(e["source"])
        visited = set(seed_syms)
        frontier = set(seed_syms)
        depth = 0
        while frontier and depth < 3:
            nxt = set()
            for node in frontier:
                for caller in rev.get(node, ()):
                    if caller not in visited:
                        visited.add(caller)
                        nxt.add(caller)
            depth += 1
            if nxt:
                files = sorted({syms[x]["file"] for x in nxt if x in syms})
                print(f"Hop {depth}: {len(nxt)} symbols across {len(files)} files")
                for f in files[:20]:
                    print(f"  - {f}")
            frontier = nxt
        if len(visited) == len(seed_syms):
            print("No upstream callers found for query.")
    else:
        print(f"Unknown command: {cmd}")
        sys.exit(1)

if __name__ == "__main__":
    main()

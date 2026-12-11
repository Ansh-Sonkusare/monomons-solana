#!/usr/bin/env python3
"""Builds target/idl/monomons.json without the anchor CLI.

Runs anchor-lang's idl-build print tests and assembles their sections the way `anchor idl build` does.
Usage, from the repo root: python3 scripts/build-idl.py [package]  (default monomons; v4 is monomons-v4)
"""
import json, re, subprocess, pathlib, sys

pkg = sys.argv[1] if len(sys.argv) > 1 else "monomons"

out = subprocess.run(
    ["cargo", "test", "-p", pkg, "--lib", "--features", "idl-build",
     "__anchor_private_print_idl", "--", "--show-output", "--quiet"],
    capture_output=True, text=True, check=True).stdout

def sections(name):
    return [json.loads(m) for m in re.findall(rf"--- IDL begin {name} ---\n(.*?)\n--- IDL end {name} ---", out, re.S)]

short = lambda s: re.sub(r"\b(?:\w+::)+(\w+)", r"\1", s)
idl = json.loads(short(json.dumps(sections("program")[0])))
idl["address"] = sections("address")[0]
idl["errors"] = sections("errors")[0]
types = {t["name"]: t for t in idl.get("types", [])}
idl["events"] = []
for ev in sections("event"):
    ev = json.loads(short(json.dumps(ev)))
    idl["events"].append(ev["event"])
    for t in ev["types"]:
        types.setdefault(t["name"], t)
idl["types"] = list(types.values())

path = pathlib.Path(f"idl/{pkg}.json")
path.parent.mkdir(parents=True, exist_ok=True)
path.write_text(json.dumps(idl, indent=2) + "\n")
print(f"wrote {path}: {len(idl['instructions'])} instructions, {len(idl['errors'])} errors, {len(idl['events'])} events")

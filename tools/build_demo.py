#!/usr/bin/env python3
"""Sync decoders/seedforge.glsl, Wasm, and presets.json into demo/."""
import base64
import json
import pathlib
import shutil

repo = pathlib.Path(__file__).resolve().parent.parent
shutil.copy2(repo / "decoders" / "seedforge.glsl", repo / "demo" / "seedforge.glsl")
wasm_src = (
    repo / "wasm" / "target" / "wasm32-unknown-unknown" / "release"
    / "seedforge_wasm.wasm"
)
if wasm_src.exists():
    shutil.copy2(wasm_src, repo / "demo" / "seedforge.wasm")

preset_meta = [
    ("granite_fbm", "Granite Rock"),
    ("warped_marble", "Carrara Marble"),
    ("cracked_voronoi", "Cracked Earth"),
    ("anisotropic_bark", "Weathered Bark"),
    ("gabor_fabric", "Woven Fabric"),
    ("pitted_rust", "Oxidized Rust"),
    ("staggered_brick", "Terracotta Brick"),
    ("cellular_pebbles", "River Pebbles"),
    ("rippled_sand", "Desert Ripples"),
    ("cumulus_clouds", "Cumulus Clouds"),
]
presets = []
for fname, label in preset_meta:
    raw = (repo / "benchmarks" / "presets" / f"{fname}.sfg").read_bytes()
    b64 = base64.urlsafe_b64encode(raw).decode("ascii").rstrip("=")
    presets.append({"id": fname, "label": label, "b64": b64})

(repo / "demo" / "presets.json").write_text(
    json.dumps(presets, indent=2) + "\n", encoding="utf-8", newline="\n"
)
print("Synced demo/seedforge.glsl, demo/seedforge.wasm, and demo/presets.json.")

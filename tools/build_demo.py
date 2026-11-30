#!/usr/bin/env python3
"""Bundle decoders/seedforge.glsl, demo/seedforge.wasm, and 10 .sfg presets into demo/index.html."""
import base64
import json
import pathlib

repo = pathlib.Path(__file__).resolve().parent.parent
tpl = (repo / "demo" / "template.html").read_text(encoding="utf-8")
glsl = (repo / "decoders" / "seedforge.glsl").read_text(encoding="utf-8")
wasm_b64 = base64.b64encode((repo / "demo" / "seedforge.wasm").read_bytes()).decode("ascii")

preset_meta = [
    ("granite_fbm",      "Granite Rock"),
    ("warped_marble",    "Carrara Marble"),
    ("cracked_voronoi",  "Cracked Earth"),
    ("anisotropic_bark", "Weathered Bark"),
    ("gabor_fabric",     "Woven Fabric"),
    ("pitted_rust",      "Oxidized Rust"),
    ("staggered_brick",  "Terracotta Brick"),
    ("cellular_pebbles", "River Pebbles"),
    ("rippled_sand",     "Desert Ripples"),
    ("cumulus_clouds",   "Cumulus Clouds"),
]
presets = []
for fname, label in preset_meta:
    raw = (repo / "benchmarks" / "presets" / f"{fname}.sfg").read_bytes()
    b64 = base64.urlsafe_b64encode(raw).decode("ascii").rstrip("=")
    presets.append({"id": fname, "label": label, "b64": b64})

out = (
    tpl.replace("__SEEDFORGE_GLSL__", glsl)
       .replace("__SEEDFORGE_WASM_BASE64__", wasm_b64)
       .replace("__SEEDFORGE_PRESETS_JSON__", json.dumps(presets))
)
(repo / "demo" / "index.html").write_text(out, encoding="utf-8", newline="\n")
print(f"Built standalone SeedForge demo/index.html ({len(out):,} bytes)")

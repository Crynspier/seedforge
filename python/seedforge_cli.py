#!/usr/bin/env python3
"""
SeedForge Python Convenience Wrapper (PNG/JPG/WebP <-> .sfg via native Rust CLI).

Usage:
  python python/seedforge_cli.py encode rock.png -o rock.sfg [--iters 140]
  python python/seedforge_cli.py decode rock.sfg -o out.png [--size 512]
  python python/seedforge_cli.py inspect rock.sfg
"""
import argparse
import os
import pathlib
import subprocess
import tempfile

from PIL import Image

REPO = pathlib.Path(__file__).resolve().parent.parent


def find_cli() -> pathlib.Path:
    exe = "seedforge.exe" if os.name == "nt" else "seedforge"
    cand = REPO / "encoder" / "target" / "release" / exe
    if not cand.exists():
        raise FileNotFoundError(
            f"Native CLI not found at {cand}. "
            "Run `cd encoder && cargo build --release`."
        )
    return cand


def main():
    ap = argparse.ArgumentParser(
        description="SeedForge inverse-procedural texture micro-codec"
    )
    sub = ap.add_subparsers(dest="cmd", required=True)

    p_enc = sub.add_parser("encode", help="Encode image into 64-256 byte .sfg")
    p_enc.add_argument("input")
    p_enc.add_argument("-o", "--output", required=True)
    p_enc.add_argument("--iters", type=int, default=140)

    p_dec = sub.add_parser("decode", help="Decode .sfg to PNG albedo/normal")
    p_dec.add_argument("input")
    p_dec.add_argument("-o", "--output", required=True)
    p_dec.add_argument("--size", type=int, default=512)
    p_dec.add_argument("--normal", default=None)

    p_ins = sub.add_parser("inspect", help="Disassemble .sfg and print URL hash")
    p_ins.add_argument("input")

    args = ap.parse_args()
    cli = find_cli()

    if args.cmd == "encode":
        with tempfile.TemporaryDirectory() as td:
            ppm = pathlib.Path(td) / "in.ppm"
            Image.open(args.input).convert("RGB").save(ppm, format="PPM")
            cmd = [
                str(cli), "encode", str(ppm), "-o", args.output,
                "--iters", str(args.iters),
            ]
            subprocess.run(cmd, check=True)
    elif args.cmd == "decode":
        with tempfile.TemporaryDirectory() as td:
            ppm = pathlib.Path(td) / "out.ppm"
            n_ppm = pathlib.Path(td) / "norm.ppm"
            cmd = [
                str(cli), "decode", args.input, "-o", str(ppm),
                "--size", str(args.size),
            ]
            if args.normal:
                cmd += ["--normal", str(n_ppm)]
            subprocess.run(cmd, check=True)
            Image.open(ppm).save(args.output)
            if args.normal:
                Image.open(n_ppm).save(args.normal)
    elif args.cmd == "inspect":
        subprocess.run([str(cli), "inspect", args.input], check=True)


if __name__ == "__main__":
    main()

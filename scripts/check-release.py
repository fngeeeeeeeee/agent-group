"""Validate a Windows preview tag against both manifests and lockfiles."""

import json
import re
import sys
import tomllib
from pathlib import Path


def check_release(tag, root):
    if not re.fullmatch(r"v(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", tag):
        raise ValueError("Expected a version tag like v1.2.3")

    def read(path):
        return (root / path).read_text(encoding="utf-8")

    lock = json.loads(read("package-lock.json"))
    cargo = tomllib.loads(read("src-tauri/Cargo.toml"))["package"]
    packages = tomllib.loads(read("src-tauri/Cargo.lock"))["package"]
    [local] = [p for p in packages if p["name"] == cargo["name"] and "source" not in p]
    versions = {
        "package.json": json.loads(read("package.json"))["version"],
        "package-lock.json": lock["version"],
        "package-lock.json root": lock["packages"][""]["version"],
        "tauri.conf.json": json.loads(read("src-tauri/tauri.conf.json"))["version"],
        "Cargo.toml": cargo["version"],
        "Cargo.lock": local["version"],
    }
    for name, version in versions.items():
        if version != tag[1:]:
            raise ValueError(f"{name} has version {version}, expected {tag[1:]}")
    print(f"Verified {tag} against all manifests and locks")


if __name__ == "__main__":
    root = Path(__file__).resolve().parents[1]
    version = json.loads((root / "package.json").read_text(encoding="utf-8"))["version"]
    check_release(sys.argv[1] if len(sys.argv) > 1 else f"v{version}", root)

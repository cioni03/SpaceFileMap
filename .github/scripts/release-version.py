"""Set only the app package entries in a disposable CI checkout."""

import re
import sys
from pathlib import Path


def replace_version(text, section, package, version):
    pattern = rf'(?m)(^\[{section}\]\nname = "{package}"\nversion = ")[^"\n]+(")'
    updated, count = re.subn(pattern, lambda m: f"{m[1]}{version}{m[2]}", text)
    if count != 1:
        raise SystemExit(f"Expected exactly one {package} entry in [{section}]")
    return updated


version = sys.argv[1]
if not re.fullmatch(r"(0|[1-9][0-9]{0,4})(\.(0|[1-9][0-9]{0,4})){2}", version) or any(
    int(part) > 65535 for part in version.split(".")
):
    raise SystemExit("Use a stable X.Y.Z version, each component between 0 and 65535.")

if "--validate-only" not in sys.argv[2:]:
    files = [
        (Path("Cargo.toml"), "package"),
        (Path("Cargo.lock"), r"\[package\]"),
    ]
    updates = [
        (path, replace_version(path.read_text(encoding="utf-8"), section, "spacefilemap", version))
        for path, section in files
    ]
    for path, text in updates:
        path.write_bytes(text.encode("utf-8"))

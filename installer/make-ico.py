#!/usr/bin/env python3
"""Refresh the Windows and browser icons from LinkX's tray artwork."""
from pathlib import Path
import shutil
import subprocess
import tempfile

root = Path(__file__).resolve().parent.parent
with tempfile.TemporaryDirectory() as directory:
    subprocess.run(
        ["cargo", "run", "--locked", "-p", "uulan-ui", "--features", "icon-export",
         "--bin", "app-icon", "--", "--desktop", directory],
        cwd=root, check=True)
    shutil.copyfile(Path(directory) / "LinkX.ico", root / "installer/LinkX.ico")
    shutil.copyfile(Path(directory) / "icon.png", root / "crates/web/page/icon.png")

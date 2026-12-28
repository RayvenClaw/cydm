# Copyright (C) 2026 RayvenClaw
# SPDX-License-Identifier: GPL-3.0-only
# Runs before every build: the web GUI is stored and sent compressed.
import gzip
from pathlib import Path

web = Path("web")
data = gzip.compress((web / "index.html").read_bytes(), 9, mtime=0)
out = web / "index.html.gz"
if not out.exists() or out.read_bytes() != data:
    out.write_bytes(data)

#!/usr/bin/env bash
# SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
# SPDX-License-Identifier: GPL-3.0-or-later
# run-all.sh: stills for each export (one client at a time).
set -uo pipefail
W=$(cd "$(dirname "$0")/.." && pwd); cd "$W"
for job in "$@"; do
  tag=${job%:*} area=${job#*:}
  while pgrep -x nwmain-linux > /dev/null; do sleep 10; done
  scripts/client-prep.sh "$tag" "$area" > /dev/null
  rm -rf "stills/$tag-$area"
  timeout 1500 python3 scripts/stills.py "$W/stills/$tag-$area" lsshow 2>&1 | tail -3
done

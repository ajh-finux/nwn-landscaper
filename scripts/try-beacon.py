# SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
# SPDX-License-Identifier: GPL-3.0-or-later
"""Puts Cloudflare Web Analytics' beacon in the published /try/ page (scripts/try-page.sh), and lets the page's
Content-Security-Policy load it and report. The editor itself (the app, a team server) never has it.

Usage: try-beacon.py INDEX_HTML TOKEN
"""

import pathlib
import sys

path, token = pathlib.Path(sys.argv[1]), sys.argv[2]
page = path.read_text()
csp = page.index("Content-Security-Policy")
for directive, origin in (("script-src", "https://static.cloudflareinsights.com"), ("connect-src", "https://cloudflareinsights.com")):
    at = page.index(directive + " ", csp) + len(directive)
    page = page[:at] + " " + origin + page[at:]
tag = f"<script type='module' src='https://static.cloudflareinsights.com/beacon.min.js' data-cf-beacon='{{\"token\": \"{token}\"}}'></script>"
path.write_text(page.replace("</head>", tag + "</head>", 1))

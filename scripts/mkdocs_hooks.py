# SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
# SPDX-License-Identifier: GPL-3.0-or-later
"""MkDocs hooks for the handbook site (mkdocs.yml).

- Links from a page to a file outside docs/ (the README, packs/) point at that file on GitHub, so the documents keep the
  relative links that work on GitHub and lychee checks, and the strict build still fails on a link that leads nowhere.
- With SITE_BEACON_TOKEN set (the published site's build), each page carries Cloudflare Web Analytics' beacon.
- The showcase page's `<!-- showcase -->` marker becomes a gallery of cards drawn from docs/assets/showcase/index.json (the
  editor's File, Open a showcase reads the same list).
- The report page's `<!-- report-form -->` marker becomes its form (REPORT_FORM; docs/javascripts/report.js sends it), as
  markdownlint allows no form in the Markdown.
"""

import html
import json
import os
import re
import urllib.parse

LINK = re.compile(r"\]\((?!https?:|mailto:|#)([^)\s]+)\)")
VIDEO = (".mp4", ".webm", ".mov")
SHOWCASE = "assets/showcase"

# The report page's form (docs/report.md): docs/javascripts/report.js fills it from the editor's draft and sends it.
REPORT_FORM = """
<form id="report-form" class="report-form" novalidate>
<label for="report-title">Title <span class="report-hint">(optional: a few words)</span></label>
<input id="report-title" name="title" type="text" maxlength="120" autocomplete="off" placeholder="Export stops at 40%">
<label for="report-text">What happened</label>
<textarea id="report-text" name="text" rows="14" maxlength="8000" required>What happened:

What I expected:

Steps:

</textarea>
<p class="report-hint" id="report-count"></p>
<div class="report-facts">
<label>Editor <input id="report-app" name="app" type="text" maxlength="60" autocomplete="off" placeholder="0.9.0"></label>
<label>Engine <input id="report-engine" name="engine" type="text" maxlength="60" autocomplete="off" placeholder="0.9.0"></label>
<label>Runs on
<input id="report-platform" name="platform" type="text" maxlength="60" autocomplete="off" placeholder="Windows desktop app">
</label>
</div>
<div id="report-turnstile" class="report-turnstile"></div>
<p class="report-public"><strong>Your report becomes a public GitHub issue</strong>, so leave out anything private. We can't reply
to you unless you leave a way to reach you in the text, such as a Discord name.</p>
<button id="report-send" class="md-button md-button--primary" type="submit" disabled>Send</button>
<div id="report-result" class="report-result" role="status" aria-live="polite"></div>
</form>

<noscript>This form needs JavaScript: file an issue on GitHub instead (below).</noscript>
"""


def on_page_markdown(markdown, page, config, files):
    docs = os.path.abspath(config["docs_dir"])
    root = os.path.dirname(docs)
    blob = config["repo_url"].rstrip("/") + "/blob/master/"
    here = os.path.dirname(os.path.join(docs, page.file.src_path))

    def outside(m):
        target, _, anchor = m.group(1).partition("#")
        path = os.path.normpath(os.path.join(here, target))
        if path.startswith(docs + os.sep) or not path.startswith(root + os.sep):
            return m.group(0)
        url = blob + os.path.relpath(path, root).replace(os.sep, "/") + (f"#{anchor}" if anchor else "")
        return f"]({url})"

    markdown = LINK.sub(outside, markdown)
    if "<!-- showcase -->" in markdown:
        with open(os.path.join(docs, SHOWCASE, "index.json"), encoding="utf-8") as f:
            entries = [site_paths(e) for e in json.load(f)]
        markdown = markdown.replace("<!-- showcase -->", gallery(entries, "../" * page.url.count("/")))
    markdown = markdown.replace("<!-- report-form -->", REPORT_FORM)
    return markdown


def site_paths(e):
    """Entry `e` of the showcase's index.json with its paths (relative to that folder) as paths from the site's root."""
    return {k: f"{SHOWCASE}/{v}" if k in ("still", "clip", "area") and v and not re.match(r"[a-z]+:", v) else v for k, v in e.items()}


def gallery(entries, up):
    """One card per entry: the clip (a video file plays in place; any other link opens), its still, a title and a line.
    `up` leads from the page's address back to the site's root, where the stills' paths start."""
    cards = []
    for e in entries:
        title = html.escape(e["title"])
        still = html.escape(up + e["still"]) if e.get("still") else ""
        clip = e.get("clip", "")
        if clip and not re.match(r"[a-z]+:", clip):
            clip = up + clip
        text = html.escape(e.get("text", ""))
        if clip.lower().endswith(VIDEO):
            media = (
                f'<video controls preload="none" playsinline poster="{still}">'
                f'<source src="{html.escape(clip)}">{title}</video>'
            )
        elif still:
            media = f'<img src="{still}" alt="{title}" loading="lazy">'
            if clip:
                media = f'<a class="no-lightbox" href="{html.escape(clip)}">{media}</a>'
        else:
            media = '<div class="showcase-empty">Clip to come</div>'
        # (each part kept whole, so a narrow card breaks the line only between them)
        size = "".join(f"<span>{html.escape(part)}</span>" for part in size_line(e).split(" · ") if part)
        size = f'<span class="showcase-size">{size}</span>' if size else ""
        caption = f"<figcaption><strong>{title}</strong><br>{text}{size}{actions(e, up)}</figcaption>"
        cards.append(f'<figure class="showcase-card">{media}{caption}</figure>')
    return '\n<div class="showcase">\n' + "\n".join(cards) + "\n</div>\n"


def size_line(e):
    """What entry `e` costs to export (scripts/measure-showcase.mjs writes it): tiles and metres, its hak, its baked objects.
    The editor's File, Open a showcase says the same (its showcase.js, sizeLine); MB are 1024 x 1024 bytes there too."""
    tiles = e.get("tiles")
    if not (isinstance(tiles, list) and len(tiles) == 2):
        return ""
    x, y = tiles
    parts = [f"{x} × {y} tiles ({x * 10} × {y * 10} m)"]
    if e.get("hak_bytes"):
        mb = e["hak_bytes"] / (1024 * 1024)
        parts.append(f"{mb:.1f} MB hak" if mb < 10 else f"{int(mb + 0.5)} MB hak")
    if isinstance(e.get("baked"), int):
        parts.append(f"{e['baked']:,} baked objects")
    return " · ".join(parts)


def actions(e, up):
    """A card's links for its `area`: open it in /try/ (hidden until /try/ says it opens a linked area: docs/javascripts/
    showcase.js) and download it. /try/ reads `area` from its own address, so the path starts one folder up from it."""
    area = e.get("area")
    if not area:
        return ""
    name = html.escape(os.path.basename(area))
    open_url = html.escape(f"{up}try/?area={urllib.parse.quote('../' + area)}")
    return (
        '<span class="showcase-actions">'
        f'<a class="showcase-open" href="{open_url}" hidden>Open in Landscaper</a>'
        f'<a href="{html.escape(up + area)}" download="{name}">Download</a>'
        "</span>"
    )


def beacon():
    """Cloudflare Web Analytics' tag for the published site (SITE_BEACON_TOKEN, a public site token), else nothing."""
    token = os.environ.get("SITE_BEACON_TOKEN", "")
    if not re.fullmatch(r"[0-9a-f]{32}", token):
        return ""
    return (
        "<script type='module' src='https://static.cloudflareinsights.com/beacon.min.js' "
        f"data-cf-beacon='{{\"token\": \"{token}\"}}'></script>"
    )


def on_post_page(output, page, config):
    tag = beacon()
    return output.replace("</head>", tag + "</head>", 1) if tag else output

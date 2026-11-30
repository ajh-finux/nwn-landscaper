#!/usr/bin/env bash
# SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
# SPDX-License-Identifier: GPL-3.0-or-later
#
# The quick part of CI, to run before every push: what first pushes most often fail on, in seconds on a warm machine. It checks
# the files that differ from origin's default branch (commits, staged, unstaged and untracked files) where a tool allows,
# the whole repository where that is as quick. scripts/check.sh is still the full set; CI runs both it and the tests.
# The same script is in nwn-landscaper and nwn-landscaper-web; it finds out what it is checking, like scripts/check.sh.
#
#   - Rust (Cargo.toml): rustfmt; the debugging switches (every `LS_*` the code reads is in src/switches.rs and
#     docs/DEBUGGING.md); clippy as CI runs it, when Rust changed; cargo-machete; cargo-deny when Cargo.lock or a manifest
#     changed. Not rustdoc or the tests: they rebuild too much.
#   - Web (biome.json): Biome and html-validate on the changed files, the vendored folders, scripts/shared-files.sh. Not the
#     tests (`node --test 'tests/*.test.js'`).
#   - Always: the changelog's fragments, then typos, Vale, markdownlint and lychee (offline) on the changed files, REUSE, and
#     gitleaks over the branch's commits.
#
# Usage: scripts/precheck.sh [--no-clippy]
#   --no-clippy  skip clippy (the slowest step after a cold build or a toolchain update)
# It reads origin as last fetched: `git fetch` first if the branch is new.
# Exit status: 0 when every check that ran passed (a tool that is not installed is skipped and named), 1 otherwise.

set -uo pipefail
cd "$(dirname "$0")/.." || exit 1

clippy=true
for arg in "$@"; do
    case "$arg" in
        --no-clippy) clippy=false ;;
        *) echo "unknown option $arg (see the top of $0)" >&2; exit 2 ;;
    esac
done

start=$SECONDS
failed=()
skipped=()
step() { printf '\n== %s\n' "$1"; }
# fail NAME HOW-TO-FIX
fail() { failed+=("$1: $2"); printf '   FAILED: %s\n' "$1"; }
have() { command -v "$1" > /dev/null || { skipped+=("$1 (not installed; STYLE.md, \"The checks\", says where to get it)"); echo "   skipped: $1 is not installed"; return 1; }; }
# check NAME HOW-TO-FIX COMMAND...
check() { local name=$1 fix=$2; shift 2; "$@" || fail "$name" "$fix"; }

# --- What changed --------------------------------------------------------------------------------------------------------
default=
for b in main master; do git rev-parse -q --verify "origin/$b" > /dev/null && { default=$b; break; }; done
[[ -n "$default" ]] || { echo "no origin/main or origin/master: run git fetch" >&2; exit 2; }
base=$(git merge-base HEAD "origin/$default") || exit 2
changed=()
while IFS= read -r f; do
    case "$f" in vendor/* | */vendor/* | LICENSES/* | LICENSE) continue ;; esac
    [[ -f "$f" ]] && changed+=("$f")
done < <({ git diff --name-only --no-renames "$base"; git ls-files --others --exclude-standard; } | LC_ALL=C sort -u)
# The changed files matching any of the globs given.
changed_like() {
    local f g
    for f in "${changed[@]}"; do
        for g in "$@"; do
            # shellcheck disable=SC2053 # a glob on purpose
            [[ "$f" == $g ]] && { printf '%s\n' "$f"; break; }
        done
    done
}
echo "${#changed[@]} file(s) differ from origin/$default (merge base ${base:0:9})"

# --- Changelog -----------------------------------------------------------------------------------------------------------
if [[ -x scripts/changelog.sh ]]; then
    step "changelog fragments (scripts/changelog.sh check)"
    # GITHUB_BASE_REF: the warnings CI gives a pull request, too (they never fail).
    check "changelog" "a fragment in changelog.d/ is only bullets ('- ' first), no headings, links to our files as ../docs/X.md" \
        env GITHUB_BASE_REF="$default" scripts/changelog.sh check
    if [[ -x tests/changelog.sh && -n "$(changed_like scripts/changelog.sh tests/changelog.sh)" ]]; then
        check "tests/changelog.sh" "the fold's test fails: fix scripts/changelog.sh" tests/changelog.sh
    fi
fi

# --- Rust ----------------------------------------------------------------------------------------------------------------
if [[ -f Cargo.toml ]]; then
    step "rustfmt"
    check rustfmt "run: cargo fmt --all" cargo fmt --all --check

    if [[ -f src/switches.rs ]]; then
        step "debugging switches (src/switches.rs, docs/DEBUGGING.md)"
        # What the test in src/switches.rs checks, without building it: every "LS_..." name in src/ is in SWITCHES, every
        # SWITCHES entry is read somewhere, and docs/DEBUGGING.md names each one in backticks.
        mapfile -t read_by_code < <(grep -rhoE --include='*.rs' --exclude=switches.rs '"LS_[A-Z0-9_]+"' src | tr -d '"' | sort -u)
        mapfile -t listed < <(grep -oE '^[[:space:]]*\(?"LS_[A-Z0-9_]+",' src/switches.rs | grep -oE 'LS_[A-Z0-9_]+' | sort -u)
        mapfile -t missing < <(comm -23 <(printf '%s\n' "${read_by_code[@]}") <(printf '%s\n' "${listed[@]}"))
        mapfile -t unused < <(comm -13 <(printf '%s\n' "${read_by_code[@]}") <(printf '%s\n' "${listed[@]}"))
        undocumented=()
        for n in "${listed[@]}"; do grep -qF "\`$n\`" docs/DEBUGGING.md || undocumented+=("$n"); done
        ((${#missing[@]})) && echo "   read by the code but not in SWITCHES: ${missing[*]}" &&
            fail "switches" "add (\"LS_NAME\", \"what it does\", X or R) to SWITCHES in src/switches.rs, and \`LS_NAME\` to docs/DEBUGGING.md"
        ((${#unused[@]})) && echo "   in SWITCHES but read by no code: ${unused[*]}" &&
            fail "switches (unused)" "remove the entry from SWITCHES in src/switches.rs and from docs/DEBUGGING.md"
        ((${#undocumented[@]})) && echo "   in SWITCHES but not in docs/DEBUGGING.md: ${undocumented[*]}" &&
            fail "switches (docs)" "name each in docs/DEBUGGING.md, in backticks, where SWITCHES lists it"
    fi

    mapfile -t rust < <(changed_like '*.rs' '*Cargo.toml' Cargo.lock '*/build.rs' clippy.toml)
    step "clippy (the shared lint set in Cargo.toml)"
    if ! $clippy; then
        echo "   skipped (--no-clippy)"
        skipped+=("clippy (--no-clippy)")
    elif ((${#rust[@]} == 0)); then
        echo "   no Rust changed"
    else
        # CI lints with the newest stable Rust, and clippy's lints change between releases: an older one fails on code CI
        # passes, or passes code CI fails. (rustup check asks the network, and exits 100 when there is an update.)
        if command -v rustup > /dev/null && behind=$({ timeout 10 rustup check 2> /dev/null || true; } | grep -E '^stable-.* update available'); then
            echo "   ${behind#stable-*- }"
            fail "Rust toolchain" "CI uses the newest stable Rust, so clippy here may disagree with it: rustup update stable"
        fi
        what=(--workspace)
        # The desktop app needs WebKitGTK's development files; without them lint the rest, as CI would still lint app/.
        if [[ -f app/Cargo.toml ]] && ! pkg-config --exists webkit2gtk-4.1 2> /dev/null; then
            app=$(sed -n 's/^name *= *"\(.*\)"/\1/p' app/Cargo.toml | head -1)
            what+=(--exclude "$app")
            echo "   note: app/ ($app) not linted: no WebKitGTK here (libwebkit2gtk-4.1-dev); CI lints it"
            skipped+=("clippy of app/ (no WebKitGTK here)")
        fi
        check clippy "fix what clippy says above; CI runs cargo clippy --workspace --all-targets --locked -- -D warnings" \
            cargo clippy "${what[@]}" --all-targets --locked --quiet -- -D warnings
    fi

    step "cargo-machete (unused dependencies)"
    have cargo-machete && check cargo-machete "remove the dependency it names from that Cargo.toml" cargo machete
    if (($(changed_like Cargo.lock '*Cargo.toml' deny.toml | wc -l))); then
        step "cargo-deny (a manifest or Cargo.lock changed)"
        have cargo-deny && check cargo-deny "see deny.toml and STYLE.md (\"Licences and REUSE\") for what is allowed" \
            cargo deny --locked check
    fi
fi

# --- Web -----------------------------------------------------------------------------------------------------------------
if [[ -f biome.json ]]; then
    mapfile -t web < <(changed_like '*.js' '*.mjs' '*.css' '*.json' '*.jsonc')
    step "Biome (format and lint: changed JavaScript, CSS, JSON)"
    if ((${#web[@]})) && have biome; then
        check biome "run: biome check --write ${web[*]} (the formatting; lints need a hand)" \
            biome ci --reporter=summary --no-errors-on-unmatched "${web[@]}"
    fi
    mapfile -t html < <(changed_like '*.html')
    if [[ -f .htmlvalidate.json ]] && ((${#html[@]})); then
        step "html-validate (changed HTML)"
        have html-validate && check html-validate "fix what html-validate says above" html-validate "${html[@]}"
    fi
    if [[ -d vendor ]]; then
        step "vendored code: a licence, a REUSE entry and a README line for each folder"
        for d in vendor/*/; do
            d=${d%/}
            ls "$d"/LICENSE* > /dev/null 2>&1 || fail "$d" "add its LICENSE file"
            grep -q "\"$d/\*\*\"" REUSE.toml 2> /dev/null || fail "$d" "add an entry for \"$d/**\" to REUSE.toml"
            grep -q "\`$d\`" README.md || fail "$d" "list \`$d\` in README.md (name, version, licence)"
        done
    fi
fi
if [[ -x scripts/shared-files.sh ]]; then
    step "shared files (scripts/shared-files.sh, offline)"
    check "shared files" "don't edit the shared files here: change nwn-bake's, then scripts/shared-files.sh --pin vX.Y.Z" \
        scripts/shared-files.sh
fi

# --- Text: spelling, writing, Markdown, links ----------------------------------------------------------------------------
step "typos (spelling, changed files)"
if ((${#changed[@]})) && have typos; then
    check typos "run: typos -w <file>, or add a real word to _typos.toml" typos --force-exclude "${changed[@]}"
fi
mapfile -t prose < <(changed_like '*.md' '*.rs' '*.js')
step "Vale (writing: changed Markdown, and comments in Rust and JavaScript)"
if ((${#prose[@]})) && have vale; then
    check vale "reword what Vale flags (STYLE.md, \"Writing\"; the rules are .vale/styles/Plain/<Rule>.yml)" \
        vale --no-wrap "${prose[@]}"
fi
mapfile -t md < <(changed_like '*.md')
step "markdownlint (changed Markdown)"
if ((${#md[@]})) && have markdownlint-cli2; then
    check markdownlint "run: markdownlint-cli2 --fix <file> (most rules), then fix the rest by hand (.markdownlint.jsonc)" \
        markdownlint-cli2 "${md[@]}"
fi
step "lychee (links in changed Markdown to our own files)"
if ((${#md[@]})) && have lychee; then
    check lychee "fix the link or the anchor it names (a heading's anchor changes with its words)" \
        lychee --no-progress --offline "${md[@]}"
fi

# --- Licences and secrets ------------------------------------------------------------------------------------------------
step "REUSE (every file has its copyright and licence)"
have reuse && check REUSE "copy the SPDX header of a file beside it, or add the file to REUSE.toml" reuse --root . lint --quiet
step "gitleaks (this branch's commits)"
if have gitleaks && [[ "$(git rev-parse HEAD)" != "$base" ]]; then
    check gitleaks "take the secret out of the branch's history (rewrite the commit) and revoke it" \
        gitleaks git --redact --no-banner --log-level=warn --log-opts="$base..HEAD" .
fi

# --- Summary -------------------------------------------------------------------------------------------------------------
echo
printf 'precheck: %d s, %d changed file(s) against origin/%s\n' $((SECONDS - start)) "${#changed[@]}" "$default"
if ((${#skipped[@]})); then
    printf 'Skipped (%d):\n' "${#skipped[@]}"
    printf '  - %s\n' "${skipped[@]}"
fi
if ((${#failed[@]})); then
    printf 'Failed (%d), and how to fix each:\n' "${#failed[@]}"
    printf '  - %s\n' "${failed[@]}"
    exit 1
fi
echo "Every check that ran passed. CI also runs scripts/check.sh and the tests."

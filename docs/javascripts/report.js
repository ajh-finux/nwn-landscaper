// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

// The report page (docs/report.md): fills the form from a draft in the address's fragment (`#draft=` and the base64url of
// `{ title?, text, app?, engine?, platform? }`, which the editor's Help > Report a problem… writes and no server ever sees),
// and sends it with a Cloudflare Turnstile token to the relay, which files it as a public issue (PRIVACY.md).

// The Turnstile widget landscaper-report (Cloudflare), allowed on landscaper.layonara.com only. Its test sitekey, which always
// passes anywhere, is 1x00000000000000000000AA.
const TURNSTILE_SITEKEY = '0x4AAAAAAGcS40gDv2c5s_mB';
const RELAY = 'https://landscaper-report.orth-22e.workers.dev/report';
const MIN_TEXT = 10;
const MAX_TEXT = 8000;

const form = document.getElementById('report-form');
if (form) initReport(form);

/** The draft in `hash` (`#draft=...`), or null when there is none or it can't be read. */
function readDraft(hash) {
    const code = new URLSearchParams(hash.replace(/^#/, '')).get('draft');
    if (!code) return null;
    try {
        const bin = atob(code.replace(/-/g, '+').replace(/_/g, '/'));
        const draft = JSON.parse(new TextDecoder().decode(Uint8Array.from(bin, c => c.charCodeAt(0))));
        return draft && typeof draft === 'object' ? draft : null;
    } catch {
        return null;
    }
}

function initReport(form) {
    const $ = id => document.getElementById(id);
    const fields = { title: $('report-title'), text: $('report-text'), app: $('report-app'), engine: $('report-engine'), platform: $('report-platform') };
    const send = $('report-send');
    const result = $('report-result');
    const count = $('report-count');
    let token = null;
    let widget = null;
    let sending = false;

    const draft = readDraft(location.hash);
    if (draft) for (const [k, input] of Object.entries(fields)) if (typeof draft[k] === 'string') input.value = draft[k].slice(0, input.maxLength);

    // (what was typed, the three questions of the blank form left out)
    const said = () => fields.text.value.replace(/^(What happened|What I expected|Steps):[ \t]*$/gm, '').trim().length;
    const ready = () => {
        const n = said();
        count.textContent = n < MIN_TEXT ? `At least ${MIN_TEXT} characters.` : `${fields.text.value.length} of ${MAX_TEXT} characters.`;
        send.disabled = sending || !token || n < MIN_TEXT;
    };
    fields.text.addEventListener('input', ready);
    ready();

    const show = (kind, ...parts) => {
        result.className = `report-result report-${kind}`;
        result.replaceChildren(...parts);
    };
    const link = (href, text) => Object.assign(document.createElement('a'), { href, textContent: text, target: '_blank', rel: 'noopener' });

    // Turnstile, rendered here once its script loads (only this page loads it).
    window.onReportTurnstile = () => {
        widget = window.turnstile.render('#report-turnstile', {
            sitekey: TURNSTILE_SITEKEY,
            // (the site's own light or dark, which can differ from the computer's)
            theme: document.body.getAttribute('data-md-color-scheme') === 'slate' ? 'dark' : 'light',
            callback: t => {
                token = t;
                ready();
            },
            'expired-callback': () => {
                token = null;
                ready();
            },
            'error-callback': () => {
                token = null;
                ready();
                show('error', "The check that you aren't a robot couldn't load. Reload the page to try again.");
            },
        });
    };
    const script = document.createElement('script');
    script.src = 'https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit&onload=onReportTurnstile';
    script.async = true;
    script.onerror = () => show('error', "The check that you aren't a robot couldn't load (is something blocking challenges.cloudflare.com?).");
    document.head.append(script);

    form.addEventListener('submit', async e => {
        e.preventDefault();
        if (send.disabled) return;
        const body = { turnstile: token };
        for (const [k, input] of Object.entries(fields)) {
            const v = input.value.trim();
            if (v) body[k] = v;
        }
        sending = true;
        ready();
        show('wait', 'Sending…');
        try {
            const res = await fetch(RELAY, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
            const answer = await res.json().catch(() => ({}));
            if (answer.ok && answer.url) {
                const issue = link(answer.url, `issue #${answer.number}`);
                if (answer.duplicate) show('done', 'This was already reported: ', issue, '. Add anything new there.');
                else show('done', 'Thank you. Your report is ', issue, '.');
            } else show('error', answer.error || `The report couldn't be sent (${res.status}). Try again later.`);
        } catch {
            show('error', "The report couldn't be sent: the connection failed. Try again later.");
        }
        sending = false;
        // (a token is good for one try)
        token = null;
        if (widget !== null) window.turnstile.reset(widget);
        ready();
    });
}

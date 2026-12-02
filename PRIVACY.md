# Privacy: the report page

The handbook's [report page](https://landscaper.layonara.com/report/) and the editor's **Help > Report a problem…** send a
problem report to us. This is what happens to it.

## What the editor puts in the draft

**Help > Report a problem…** opens the report page in your browser with a draft: the editor's and the engine's versions, where
the editor runs (for example "Windows desktop app"), and the last errors the editor met (up to 10: errors in the page, failed
requests to the engine as their path and status, and errors it showed you). It takes your home folder's name and your signed-in
name out of them first. The draft travels in the part of the address after `#`, which your browser never sends to any server:
nothing leaves your computer until you press **Send**, and you can change or delete any of it before.

## What Send sends

The title, the text and the three short fields as they are in the form when you press Send, with a token from Cloudflare
Turnstile (the check that you aren't a robot). They go to a small service of ours on Cloudflare, which files them as an issue on
[plenarius/nwn-landscaper](https://github.com/plenarius/nwn-landscaper/issues).

**The issue is public.** Anyone can read it, and it stays unless it is removed. Don't put anything private in a report. We can't
reply to you unless you leave a way to reach you in the text, such as a Discord name.

## What the service keeps

- **Rate limit:** at most 5 tries an hour and 15 a day from one address, sent or not. To count them it keeps a salted hash of your IP
  address for up to two days, never the address as is, and doesn't log it.
- **The same report twice:** a hash of the text is kept for 90 days, so sending the same text again links the earlier issue
  instead of filing a new one.
- Turnstile is Cloudflare's: see [Cloudflare's Turnstile privacy addendum](https://www.cloudflare.com/turnstile-privacy-policy/).
- Nothing else: no account, no cookies of ours, no copy of the report beyond the issue.

## Having a report removed

There's no email for this. Ask on the issue tracker (open a new issue naming the report) or on the Landscaper's Neverwinter
Vault page, and we will remove it.

## On a team server

On a team server (such as Layonara's Forge) the report doesn't use the page or the service above: the editor sends it through the
team's own server to the team, with your sign-in name and the versions, area and errors you chose to send. The team that runs the
server keeps it; ask them what they do with it.

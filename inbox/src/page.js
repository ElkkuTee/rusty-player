// The private page. It has no scripts, so nothing in a message can ever run.
export const PER_PAGE = 50;

const STYLE = `
:root { color-scheme: dark; --base: #070b16; --card: #111830; --well: #16203d; --line: #9db2ff24; --text: #eef1fb; --soft: #9aa6c4; --moon: #f2e3a9; --on-moon: #0b1126; --danger: #ff8c9b; }
* { box-sizing: border-box; margin: 0; }
body { min-height: 100dvh; padding: 48px 20px max(48px, env(safe-area-inset-bottom)); background: radial-gradient(900px 500px at 80% -10%, #1d2c5c, transparent) no-repeat fixed, var(--base); color: var(--text); font: 16px/1.55 "Segoe UI", system-ui, sans-serif; }
main { max-width: 680px; margin: 0 auto; }
header { display: flex; align-items: center; gap: 12px; margin: 0 -12px 28px 0; }
h1 { flex: 1; font-size: 30px; line-height: 1.2; }
h1 span { margin-left: 6px; color: var(--soft); font-size: 18px; font-weight: 400; font-variant-numeric: tabular-nums; }
ol { display: grid; gap: 12px; padding: 0; list-style: none; }
li { padding: 20px; border: 1px solid var(--line); border-radius: 18px; background: var(--card); }
li p { white-space: pre-wrap; overflow-wrap: anywhere; text-wrap: pretty; }
li footer { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 0 12px; margin: 8px -12px -10px 0; color: var(--soft); font-size: 14px; }
form { display: contents; }
details { display: flex; align-items: center; margin-left: auto; }
details[open] summary { display: none; }
summary { list-style: none; }
summary::-webkit-details-marker { display: none; }
button, summary, .more { display: inline-flex; align-items: center; justify-content: center; min-height: 44px; padding: 0 12px; border: 0; border-radius: 22px; background: none; color: var(--soft); font: inherit; font-size: 14px; text-decoration: none; user-select: none; cursor: pointer; transition: background .15s, color .15s; }
button:hover, summary:hover, .more:hover { background: var(--well); color: var(--text); }
.danger, .danger:hover { color: var(--danger); animation: wait .6s; }
/* A double click on Delete doesn't press the second button too. */
@keyframes wait { 0%, 99% { pointer-events: none; opacity: .5; } }
.more { display: flex; margin: 20px auto 0; width: fit-content; }
:focus-visible { outline: 2px solid var(--moon); outline-offset: 2px; }
.door { display: grid; gap: 16px; max-width: 340px; padding-top: 18vh; }
.door h1 { text-align: center; }
.door form { display: grid; gap: 12px; }
input { width: 100%; min-height: 48px; padding: 0 16px; border: 1px solid #7f8cb5; border-radius: 14px; background: var(--well); color: var(--text); font: inherit; }
input::placeholder { color: var(--soft); opacity: 1; }
.main, .main:hover { min-height: 48px; background: var(--moon); color: var(--on-moon); font-size: 16px; font-weight: 600; }
.note { color: var(--soft); text-align: center; }
.wrong { color: var(--danger); text-align: center; }
@media (prefers-reduced-motion: reduce) { * { transition: none !important; } }
`;

export const escape = (text) => String(text).replace(/[&<>"']/g, (sign) => `&#${sign.charCodeAt(0)};`);

function html(body, status = 200) {
  const nonce = crypto.randomUUID();
  const page = `<!DOCTYPE html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<title>Feedback</title>
<style nonce="${nonce}">${STYLE}</style>
<main${body}</main>
</html>`;
  return new Response(page, {
    status,
    headers: {
      "content-type": "text/html; charset=utf-8",
      "cache-control": "no-store",
      "content-security-policy": `default-src 'none'; style-src 'nonce-${nonce}'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'`,
      "referrer-policy": "same-origin",
      "strict-transport-security": "max-age=31536000",
      "x-content-type-options": "nosniff",
      "x-robots-tag": "noindex",
    },
  });
}

export function door(problem, status) {
  return html(
    ` class="door">
<h1>Feedback</h1>
<form method="post" action="/open">
<input type="password" name="password" placeholder="Password" aria-label="Password" autocomplete="current-password" required autofocus>
<button class="main">Open</button>
</form>
${problem ? `<p class="wrong" role="alert">${escape(problem)}</p>` : ""}`,
    status,
  );
}

export function list(found, count, zone) {
  const shown = found.slice(0, PER_PAGE);
  return html(`>
<header><h1>Feedback <span>${count}</span></h1><form method="post" action="/close"><button>Sign out</button></form></header>
${shown.length ? `<ol>${shown.map((one) => card(one, zone)).join("")}</ol>` : `<p class="note">Nothing yet.</p>`}
${found.length > PER_PAGE ? `<a class="more" href="/?before=${shown.at(-1).id}">Older</a>` : ""}`);
}

const card = ({ id, at, text, version, system }, zone) => `<li>
<p>${escape(text)}</p>
<footer><span>${when(at, zone)} · ${escape(version)} · ${escape(system)}</span>
<details><summary>Delete</summary><form method="post" action="/delete"><input type="hidden" name="id" value="${id}"><button class="danger">Delete for good</button></form></details></footer>
</li>`;

function when(at, zone = "UTC") {
  const date = new Date(at);
  const said = new Intl.DateTimeFormat("en-GB", { dateStyle: "medium", timeStyle: "short", timeZone: zone }).format(date);
  return `<time datetime="${date.toISOString()}">${said}</time>`;
}

// Takes the feedback from the app, and shows it on a private page.
import { cookie, hasPassword, isRight, isSignedIn, noCookie } from "./door.js";
import { tell } from "./discord.js";
import { forget, giveBack, scramble, take, tooManyPasswords, wrongPassword } from "./limits.js";
import { door, list, PER_PAGE } from "./page.js";

const MOST_LETTERS = 1000;
const MOST_BYTES = 16 * 1024;

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    if (url.protocol === "http:" && !isThisComputer(url)) return answer(308, { location: url.href.replace("http:", "https:") });
    try {
      const route = routes[`${request.method} ${url.pathname}`];
      return route ? await route(request, env, ctx, url) : answer(404);
    } catch (error) {
      console.error(JSON.stringify({ message: "failed", path: url.pathname, error: String(error?.message ?? error) }));
      return answer(500);
    }
  },

  async scheduled(_event, env) {
    await forget(env.DB, Date.now());
  },
};

const routes = {
  "POST /feedback": receive,
  "GET /": show,
  "POST /open": open,
  "POST /close": async (request) => (isFromHere(request) ? back(noCookie) : answer(403)),
  "POST /delete": remove,
};

const answer = (status, headers) => new Response(null, { status, headers });
const back = (setCookie) => answer(303, { location: "/", ...(setCookie && { "set-cookie": setCookie }) });

/** Only while trying the server out. Everywhere else a password never travels in the open. */
const isThisComputer = ({ hostname }) => hostname === "127.0.0.1" || hostname === "localhost";

/** Browsers say which site a form came from, so no other site can press these buttons. */
const isFromHere = (request) => request.headers.get("origin") === new URL(request.url).origin;

const whoIs = (request, env) => scramble(request.headers.get("cf-connecting-ip") ?? "unknown", env.SCRAMBLE_KEY);

async function receive(request, env, ctx, url) {
  // Other websites can't send this kind without asking first, and we never say yes.
  if (!/^application\/json\b/i.test(request.headers.get("content-type") ?? "")) return answer(415);
  const body = await read(request);
  if (body === null) return answer(413);
  const feedback = check(body);
  if (!feedback) return answer(400);

  const now = Date.now();
  await forget(env.DB, now);
  const { id, wait } = await take(env.DB, await whoIs(request, env), now);
  if (wait > 0) return answer(429, { "retry-after": String(wait) });
  try {
    await env.DB.prepare("INSERT INTO feedback (at, text, version, system) VALUES (?1, ?2, ?3, ?4)")
      .bind(now, feedback.text, feedback.version, feedback.system)
      .run();
  } catch (error) {
    await giveBack(env.DB, id);
    throw error;
  }
  ctx.waitUntil(tell(env, url.origin, feedback));
  return answer(201);
}

/** The text of the request, or null if it's too long. */
async function read(request) {
  const reader = request.body?.getReader();
  if (!reader) return "";
  const decoder = new TextDecoder();
  let size = 0;
  let text = "";
  for (;;) {
    const { done, value } = await reader.read();
    if (done) return text + decoder.decode();
    size += value.byteLength;
    if (size > MOST_BYTES) {
      await reader.cancel();
      return null;
    }
    text += decoder.decode(value, { stream: true });
  }
}

function check(body) {
  let sent;
  try {
    sent = JSON.parse(body);
  } catch {
    return null;
  }
  if (typeof sent?.text !== "string") return null;
  // Line breaks stay, but signs that nobody can see don't.
  const text = sent.text.replace(/\r\n?/g, "\n").replace(/[^\P{C}\n\u200d]/gu, "").trim();
  const isLabel = (label) => typeof label === "string" && /^[\w.+ -]{1,30}$/.test(label);
  if (!text || [...text].length > MOST_LETTERS || !isLabel(sent.version) || !isLabel(sent.system)) return null;
  return { text, version: sent.version, system: sent.system };
}

async function show(request, env, _ctx, url) {
  const now = Date.now();
  if (!(await isSignedIn(request, env, now))) return door(hasPassword(env) ? "" : "Set PAGE_PASSWORD first.");
  const before = Number(url.searchParams.get("before")) || Number.MAX_SAFE_INTEGER;
  const [{ results }, count] = await Promise.all([
    env.DB.prepare("SELECT * FROM feedback WHERE id < ?1 ORDER BY id DESC LIMIT ?2").bind(before, PER_PAGE + 1).all(),
    env.DB.prepare("SELECT COUNT(*) AS count FROM feedback").first("count"),
  ]);
  return list(results, count, request.cf?.timezone);
}

async function open(request, env) {
  if (!isFromHere(request)) return answer(403);
  if (!hasPassword(env)) return back();
  const now = Date.now();
  const who = await whoIs(request, env);
  if (await tooManyPasswords(env.DB, who, now)) return door("Too many tries. Wait an hour.", 429);
  const typed = new URLSearchParams((await read(request)) ?? "").get("password") ?? "";
  if (await isRight(typed.trim(), env)) return back(await cookie(env, now));
  await wrongPassword(env.DB, who, now);
  return door("Wrong password.", 401);
}

async function remove(request, env) {
  if (!isFromHere(request) || !(await isSignedIn(request, env, Date.now()))) return answer(403);
  const id = Number(new URLSearchParams((await read(request)) ?? "").get("id"));
  await env.DB.prepare("DELETE FROM feedback WHERE id = ?1").bind(id).run();
  return back();
}

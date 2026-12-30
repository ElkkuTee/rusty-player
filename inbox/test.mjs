// Runs the real server in Cloudflare's own runtime on this computer: node --test
import assert from "node:assert/strict";
import { execSync } from "node:child_process";
import { readdir, readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { join } from "node:path";
import { after, before, beforeEach, test } from "node:test";
import config from "./config.mjs";
import { home } from "./src/limits.js";
import { plain } from "./src/discord.js";

const { Miniflare, Response } = createRequire(join(execSync("npm root -g").toString().trim(), "cf", "package.json"))("miniflare");
const PASSWORD = "a password for the tests";
const SITE = "https://inbox.test";
const src = new URL("./src/", import.meta.url);
let server, db, pings, discord;

async function start(settings, heard = (ping) => pings.push(ping)) {
  const names = await readdir(src);
  const files = await Promise.all(names.map(async (name) => [name, { type: "esm", contents: await readFile(new URL(name, src), "utf8") }]));
  const texts = Object.entries({ SCRAMBLE_KEY: "test key", ...settings }).map(([name, value]) => [name, { type: "text", value }]);
  const discordStandIn = async (request) => {
    heard({ to: request.url, body: await request.json() });
    return new Response(null, { status: discord });
  };
  return new Miniflare({
    logRequests: false,
    workers: [
      {
        config: {
          ...config,
          env: { ...config.env, ...Object.fromEntries(texts) },
          manifest: { mainModule: "server.js", modules: Object.fromEntries(files) },
        },
        dev: { outboundService: { type: "fetcher", handler: discordStandIn } },
      },
    ],
  });
}

async function fill(into) {
  const sql = await readFile(new URL("./migrations/0001_start.sql", import.meta.url), "utf8");
  for (const part of sql.replace(/--.*$/gm, "").split(";").filter((part) => part.trim())) await into.prepare(part).run();
}

before(async () => {
  pings = [];
  server = await start({ PAGE_PASSWORD: PASSWORD, DISCORD_WEBHOOK: "https://discord.com/api/webhooks/1/test" });
  db = await server.getD1Database("DB");
  await fill(db);
});
after(() => server.dispose());
beforeEach(async () => {
  pings = [];
  discord = 204;
  await db.batch([db.prepare("DELETE FROM feedback"), db.prepare("DELETE FROM hits")]);
});

const send = (body, { from = "1.1.1.1", type = "application/json", to = server } = {}) =>
  to.dispatchFetch(`${SITE}/feedback`, {
    method: "POST",
    headers: { "content-type": type, "cf-connecting-ip": from },
    body: typeof body === "string" ? body : JSON.stringify({ text: "Hi", version: "3.0.0", system: "Windows", ...body }),
  });
const press = (path, fields = {}, { cookie, origin = SITE, from = "1.1.1.1", to = server } = {}) =>
  to.dispatchFetch(SITE + path, {
    method: "POST",
    redirect: "manual",
    headers: { "content-type": "application/x-www-form-urlencoded", "cf-connecting-ip": from, ...(origin && { origin }), ...(cookie && { cookie }) },
    body: new URLSearchParams(fields).toString(),
  });
const look = async (cookie, path = "/", to = server) => (await to.dispatchFetch(SITE + path, { headers: cookie ? { cookie } : {} })).text();
const signIn = async () => (await press("/open", { password: PASSWORD })).headers.get("set-cookie").split(";")[0];
const kept = async () => (await db.prepare("SELECT * FROM feedback ORDER BY id").all()).results;
const earlier = (minutes) => db.prepare("UPDATE hits SET at = at - ?1").bind(minutes * 60_000).run();
const until = async (done) => {
  for (let i = 0; i < 100 && !done(); i++) await new Promise((next) => setTimeout(next, 20));
};

test("feedback is kept and Discord hears about it", async () => {
  assert.equal((await send({ text: "  More moons\r\nplease \u0007 " })).status, 201);
  const [one, ...others] = await kept();
  assert.equal(others.length, 0);
  assert.deepEqual([one.text, one.version, one.system], ["More moons\nplease", "3.0.0", "Windows"]);
  await until(() => pings.length);
  assert.equal(pings.length, 1);
  assert.deepEqual(pings[0].body.allowed_mentions, { parse: [] });
  assert.equal(pings[0].body.embeds[0].description, "More moons\nplease");
});

test("feedback is kept when Discord is broken", async () => {
  discord = 500;
  assert.equal((await send({})).status, 201);
  await until(() => pings.length);
  assert.equal((await kept()).length, 1);
});

test("everybody together gets one a minute", async () => {
  assert.equal((await send({})).status, 201);
  const busy = await send({}, { from: "2.2.2.2" });
  assert.equal(busy.status, 429);
  const wait = Number(busy.headers.get("retry-after"));
  assert.ok(wait > 50 && wait <= 60, `${wait} s, so the app waits by itself`);
  await earlier(1.01);
  assert.equal((await send({}, { from: "2.2.2.2" })).status, 201);
  assert.equal((await kept()).length, 2);
});

test("ten at the same moment still leave one", async () => {
  const codes = await Promise.all([...Array(10).keys()].map(async (i) => (await send({}, { from: `3.3.3.${i}` })).status));
  assert.equal(codes.filter((code) => code === 201).length, 1);
  assert.equal(codes.filter((code) => code === 429).length, 9);
  assert.equal((await kept()).length, 1);
});

test("one connection gets two an hour, and others still get through", async () => {
  assert.equal((await send({})).status, 201);
  await earlier(10);
  assert.equal((await send({})).status, 201);
  await earlier(2);
  const third = await send({});
  assert.equal(third.status, 429);
  const wait = Number(third.headers.get("retry-after"));
  assert.ok(wait > 47 * 60 && wait <= 48 * 60, `the first one was 12 minutes ago, so 48 minutes and not ${wait / 60}`);
  assert.equal((await send({}, { from: "2.2.2.2" })).status, 201);
  await earlier(48.1);
  assert.equal((await send({})).status, 201);
});

test("one home counts as one connection", async () => {
  assert.equal(home("2001:db8:0:1:aaaa::1"), home("2001:0DB8::1:bbbb:0:0:2"));
  assert.notEqual(home("2001:db8:0:1::1"), home("2001:db8:0:2::1"));
  assert.equal(home("::1"), "0:0:0:0");
  assert.equal(home("10.0.0.1"), "10.0.0.1");
});

test("addresses are scrambled and gone after an hour", async () => {
  await send({}, { from: "9.8.7.6" });
  const [hit] = (await db.prepare("SELECT * FROM hits").all()).results;
  assert.match(hit.who, /^[0-9a-f]{64}$/);
  assert.ok(!JSON.stringify([await kept(), hit]).includes("9.8.7.6"));
  await earlier(61);
  const { scheduled } = await server.getWorker();
  await scheduled({ cron: "*/10 * * * *" });
  assert.equal(await db.prepare("SELECT COUNT(*) AS n FROM hits").first("n"), 0);
  assert.equal((await kept()).length, 1);
});

test("nonsense is refused and doesn't use up the minute", async () => {
  for (const wrong of ["", "{", "null", "[]", { text: "" }, { text: " \n " }, { text: 5 }, { text: "a".repeat(1001) }, { version: "<b>" }, { system: "" }]) {
    assert.equal((await send(wrong)).status, 400, JSON.stringify(wrong)?.slice(0, 40));
  }
  assert.equal((await send({}, { type: "text/plain" })).status, 415);
  assert.equal((await send({ text: "a".repeat(20_000) })).status, 413);
  assert.equal((await send({ text: "🌙".repeat(1000) })).status, 201, "1000 letters fit, whatever they are");
});

test("the page needs the password", async () => {
  await send({ text: "a secret idea" });
  assert.ok(!(await look()).includes("a secret idea"));
  for (const cookie of ["__Host-inbox=", "__Host-inbox=9999999999999.abc", "__Host-inbox=9999999999999", "x=1"]) {
    assert.ok(!(await look(cookie)).includes("a secret idea"), cookie);
  }
  assert.equal((await press("/open", { password: "wrong" })).status, 401);
  const opened = await press("/open", { password: PASSWORD });
  assert.equal(opened.status, 303);
  assert.match(opened.headers.get("set-cookie"), /Secure; HttpOnly; SameSite=Strict/);
  const cookie = await signIn();
  assert.ok((await look(cookie)).includes("a secret idea"));
  const old = cookie.replace(/=\d+/, `=${Date.now() - 1}`);
  assert.ok(!(await look(old)).includes("a secret idea"));
});

test("guessing the password stops after ten tries", async () => {
  for (let i = 0; i < 10; i++) assert.equal((await press("/open", { password: `guess ${i}` })).status, 401);
  assert.equal((await press("/open", { password: PASSWORD })).status, 429);
  assert.equal((await press("/open", { password: PASSWORD }, { from: "2.2.2.2" })).status, 303, "others can still sign in");
  assert.equal((await send({})).status, 201, "and it doesn't touch the feedback");
});

test("without a long password nobody gets in", async () => {
  const heard = [];
  await Promise.all(
    [undefined, "", "short"].map(async (PAGE_PASSWORD) => {
      const shut = await start(PAGE_PASSWORD === undefined ? {} : { PAGE_PASSWORD }, (ping) => heard.push(ping));
      await fill(await shut.getD1Database("DB"));
      assert.equal((await send({ text: "a secret idea" }, { to: shut })).status, 201, "feedback still arrives");
      const answer = await press("/open", { password: PAGE_PASSWORD ?? "" }, { to: shut });
      assert.equal(answer.headers.get("set-cookie"), null);
      assert.ok(!(await look(undefined, "/", shut)).includes("a secret idea"));
      await shut.dispose();
    }),
  );
  assert.equal(heard.length, 0, "and without a webhook nobody is pinged");
});

test("only the page itself can delete", async () => {
  await send({ text: "delete me" });
  const [{ id }] = await kept();
  const cookie = await signIn();
  assert.equal((await press("/delete", { id })).status, 403);
  assert.equal((await press("/delete", { id }, { cookie, origin: "https://evil.test" })).status, 403);
  assert.equal((await press("/delete", { id }, { cookie, origin: null })).status, 403);
  assert.equal((await kept()).length, 1);
  assert.equal((await press("/delete", { id }, { cookie })).status, 303);
  assert.equal((await kept()).length, 0);
  assert.equal((await send({}, { from: "2.2.2.2" })).status, 429, "deleting doesn't open the minute again");
});

test("nothing in a message can run", async () => {
  await send({ text: `<script>alert(1)</script> "&' <img src=x onerror=alert(1)>` });
  const page = await look(await signIn());
  assert.ok(!/<script|<img/.test(page));
  assert.ok(page.includes("&#60;script&#62;"));
  assert.equal(plain("[free](https://x.y) @everyone **a**"), "\\[free\\]\\(https://x.y\\) \\@everyone \\*\\*a\\*\\*");
});

test("long lists have pages", async () => {
  await db.batch([...Array(51).keys()].map((i) => db.prepare("INSERT INTO feedback (at, text, version, system) VALUES (0, ?1, '3.0.0', 'Mac')").bind(`idea ${i}.`)));
  const cookie = await signIn();
  const first = await look(cookie);
  assert.ok(first.includes("idea 50.") && first.includes("idea 1.") && !first.includes("idea 0."));
  const second = await look(cookie, first.match(/\/\?before=\d+/)[0]);
  assert.ok(second.includes("idea 0.") && !second.includes("idea 1.") && !second.includes("Older"));
});

test("a password never travels in the open", async () => {
  const answer = await server.dispatchFetch("http://inbox.test/?before=3", { redirect: "manual" });
  assert.equal(answer.status, 308);
  assert.equal(answer.headers.get("location"), "https://inbox.test/?before=3");
});

test("anything else is not there", async () => {
  for (const path of ["/feedback", "/admin", "/delete"]) assert.equal((await server.dispatchFetch(SITE + path)).status, 404);
});

// The password of the private page.
import { hex, sign } from "./limits.js";

const SHORTEST = 12;
const DAYS = 30;
const COOKIE = "__Host-inbox";

/** Without a long password the page stays shut, so a missing setting never opens it to everybody. */
export const hasPassword = (env) => (env.PAGE_PASSWORD ?? "").trim().length >= SHORTEST;

export async function isRight(typed, env) {
  const [a, b] = await Promise.all([sign(typed, env.PAGE_PASSWORD.trim()), sign(env.PAGE_PASSWORD.trim(), env.PAGE_PASSWORD.trim())]);
  return crypto.subtle.timingSafeEqual(a, b);
}

/** A new password signs everybody out, because the old one signed their cookie. */
export async function cookie(env, now) {
  const until = now + DAYS * 24 * 60 * 60 * 1000;
  return `${COOKIE}=${until}.${await seal(until, env)}; Max-Age=${DAYS * 24 * 60 * 60}; Path=/; Secure; HttpOnly; SameSite=Strict`;
}

export const noCookie = `${COOKIE}=; Max-Age=0; Path=/; Secure; HttpOnly; SameSite=Strict`;

export async function isSignedIn(request, env, now) {
  if (!hasPassword(env)) return false;
  const found = (request.headers.get("cookie") ?? "").split(/;\s*/).find((part) => part.startsWith(`${COOKIE}=`));
  const [until, given] = (found ?? "").slice(COOKIE.length + 1).split(".");
  if (!/^\d+$/.test(until) || !given || Number(until) <= now) return false;
  const bytes = new TextEncoder();
  const [a, b] = [bytes.encode(given), bytes.encode(await seal(Number(until), env))];
  return a.length === b.length && crypto.subtle.timingSafeEqual(a, b);
}

const seal = async (until, env) => hex(await sign(`inbox ${until}`, env.PAGE_PASSWORD.trim()));

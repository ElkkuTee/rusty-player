// How often something may happen. Change the numbers here.
const MINUTE = 60_000;
export const HOUR = 60 * MINUTE;

export const FROM_EVERYBODY = { most: 1, within: MINUTE };
export const FROM_ONE_CONNECTION = { most: 2, within: HOUR };
export const WRONG_PASSWORDS = { most: 10, within: HOUR };

/** Takes a place if there is one. Gives back 0, or how many seconds to wait. */
export async function take(db, who, now) {
  const id = crypto.randomUUID();
  const { meta } = await db
    .prepare(
      `INSERT INTO hits (id, at, kind, who) SELECT ?1, ?2, 'feedback', ?3
       WHERE (SELECT COUNT(*) FROM hits WHERE kind = 'feedback' AND at > ?4) < ?5
         AND (SELECT COUNT(*) FROM hits WHERE kind = 'feedback' AND who = ?3 AND at > ?6) < ?7`,
    )
    .bind(id, now, who, now - FROM_EVERYBODY.within, FROM_EVERYBODY.most, now - FROM_ONE_CONNECTION.within, FROM_ONE_CONNECTION.most)
    .run();
  if (meta.changes > 0) return { id, wait: 0 };

  const [mine, all] = await Promise.all([
    freeAgain(db, "feedback", FROM_ONE_CONNECTION, now, who),
    freeAgain(db, "feedback", FROM_EVERYBODY, now),
  ]);
  return { id: null, wait: Math.max(mine, all, 1) };
}

export const giveBack = (db, id) => db.prepare("DELETE FROM hits WHERE id = ?1").bind(id).run();

export const wrongPassword = (db, who, now) =>
  db.prepare("INSERT INTO hits (id, at, kind, who) VALUES (?1, ?2, 'password', ?3)").bind(crypto.randomUUID(), now, who).run();

export const tooManyPasswords = async (db, who, now) => (await freeAgain(db, "password", WRONG_PASSWORDS, now, who)) > 0;

export const forget = (db, now) => db.prepare("DELETE FROM hits WHERE at <= ?1").bind(now - HOUR).run();

/** Seconds until there is a place again. 0 if there is one now. */
async function freeAgain(db, kind, { most, within }, now, who = null) {
  const blocking = await db
    .prepare("SELECT at FROM hits WHERE kind = ?1 AND at > ?2 AND (?3 IS NULL OR who = ?3) ORDER BY at DESC LIMIT 1 OFFSET ?4")
    .bind(kind, now - within, who, most - 1)
    .first("at");
  return blocking === null ? 0 : Math.ceil((blocking + within - now) / 1000);
}

/** The same connection always gives the same letters, but nobody can read the address from them without the key. */
export async function scramble(address, key) {
  return hex(await sign(home(address), key));
}

/** One home has a whole block of IPv6 addresses, so only the first half counts. */
export function home(address) {
  if (!address.includes(":")) return address;
  const [start, end] = address.split("::");
  const left = start ? start.split(":") : [];
  const right = end ? end.split(":") : [];
  const gap = end === undefined ? 0 : 8 - left.length - right.length;
  const groups = [...left, ...Array(Math.max(gap, 0)).fill("0"), ...right];
  return groups.slice(0, 4).map((group) => group.replace(/^0+(?=.)/, "").toLowerCase()).join(":");
}

export async function sign(text, key) {
  const bytes = new TextEncoder();
  const secret = await crypto.subtle.importKey("raw", bytes.encode(key), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  return crypto.subtle.sign("HMAC", secret, bytes.encode(text));
}

export const hex = (buffer) => [...new Uint8Array(buffer)].map((byte) => byte.toString(16).padStart(2, "0")).join("");

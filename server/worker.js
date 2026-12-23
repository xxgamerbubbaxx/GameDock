// GameDock's friends server. Runs as a Cloudflare Worker with a D1 database bound as DB.
//
// It knows a display name, a friend code, who is friends with whom, and what someone is playing
// right now. There are no emails or passwords: each copy of GameDock holds a random key, and
// only a fingerprint of that key is stored here.

const ONLINE_FOR = 150; // seconds since the app last checked in
const MAX_LINKS = 300;
const ADDS_A_DAY = 40;
const JOINS_A_DAY = 10; // per internet connection
const LETTERS = "23456789ABCDEFGHJKMNPQRSTUVWXYZ"; // no 0/O or 1/I/L

const TABLES = [
  `CREATE TABLE IF NOT EXISTS people (
     id INTEGER PRIMARY KEY AUTOINCREMENT, code TEXT NOT NULL UNIQUE, secret TEXT NOT NULL UNIQUE, name TEXT NOT NULL,
     playing TEXT NOT NULL DEFAULT '', hidden INTEGER NOT NULL DEFAULT 0, seen INTEGER NOT NULL,
     adds INTEGER NOT NULL DEFAULT 0, adds_day INTEGER NOT NULL DEFAULT 0)`,
  // One row per pair, smaller id first, so two people adding each other can't make two rows.
  `CREATE TABLE IF NOT EXISTS links (
     a INTEGER NOT NULL, b INTEGER NOT NULL, asker INTEGER NOT NULL, ok INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (a, b))`,
  `CREATE INDEX IF NOT EXISTS links_b ON links (b)`,
  `CREATE TABLE IF NOT EXISTS blocks (who INTEGER NOT NULL, whom INTEGER NOT NULL, PRIMARY KEY (who, whom))`,
  `CREATE INDEX IF NOT EXISTS blocks_whom ON blocks (whom)`,
  `CREATE TABLE IF NOT EXISTS joins (place TEXT PRIMARY KEY, day INTEGER NOT NULL, count INTEGER NOT NULL)`,
];
let ready = false;

class Refused extends Error {
  constructor(status, text) {
    super(text);
    this.status = status;
  }
}
const refuse = (text, status = 400) => {
  throw new Refused(status, text);
};

const now = () => Math.floor(Date.now() / 1000);
const today = () => Math.floor(now() / 86400);

function reply(body, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json; charset=utf-8", "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff" },
  });
}

/** Plain visible text on one line, so a name can't hide or flip the words around it. */
function clean(value, max) {
  if (typeof value !== "string") return "";
  const text = value.normalize("NFC").replace(/\p{C}/gu, "").replace(/\s+/gu, " ").trim();
  return [...text].slice(0, max).join("").trim();
}

function nameFrom(body) {
  const name = clean(body.name, 24);
  if (!/[\p{L}\p{N}]/u.test(name)) refuse("Pick a name with at least one letter or number.");
  return name;
}

async function fingerprint(text) {
  const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(hash)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function newCode() {
  let code = "";
  while (code.length < 8) {
    for (const b of crypto.getRandomValues(new Uint8Array(16))) {
      // Bytes past the last full set would make some letters more likely.
      if (b < 248 && code.length < 8) code += LETTERS[b % 31];
    }
  }
  return code;
}

const pair = (x, y) => (x < y ? [x, y] : [y, x]);

async function join(db, request, body) {
  const name = nameFrom(body);
  const ip = request.headers.get("CF-Connecting-IP") || "unknown";
  // One home usually has a whole block of IPv6 addresses.
  const place = await fingerprint(today() + "|" + (ip.includes(":") ? ip.split(":").slice(0, 4).join(":") : ip));
  await db.prepare("DELETE FROM joins WHERE day < ?1").bind(today()).run();
  const { count } = await db
    .prepare("INSERT INTO joins VALUES (?1, ?2, 1) ON CONFLICT (place) DO UPDATE SET count = count + 1 RETURNING count")
    .bind(place, today())
    .first();
  if (count > JOINS_A_DAY) refuse("Too many people joined from this connection today. Try again tomorrow.", 429);

  const key = [...crypto.getRandomValues(new Uint8Array(32))].map((b) => b.toString(16).padStart(2, "0")).join("");
  const made = await db
    .prepare("INSERT INTO people (code, secret, name, seen) VALUES (?1, ?2, ?3, ?4) RETURNING *")
    .bind(newCode(), await fingerprint(key), name, now())
    .first();
  return { key, ...(await view(db, made)) };
}

/** Everything the Friends tab shows. */
async function view(db, me) {
  const [links, blocked] = await db.batch([
    db
      .prepare(
        `SELECT p.id, p.name, p.playing, p.hidden, p.seen, l.ok, l.asker FROM links l
         JOIN people p ON p.id = CASE WHEN l.a = ?1 THEN l.b ELSE l.a END
         WHERE (l.a = ?1 OR l.b = ?1) AND NOT EXISTS (SELECT 1 FROM blocks WHERE who = ?1 AND whom = p.id)`,
      )
      .bind(me.id),
    db.prepare("SELECT p.id, p.name FROM blocks b JOIN people p ON p.id = b.whom WHERE b.who = ?1").bind(me.id),
  ]);
  const out = { name: me.name, code: me.code, hidden: !!me.hidden, friends: [], requests: [], sent: [], blocked: blocked.results };
  for (const p of links.results) {
    const who = { id: p.id, name: p.name };
    if (p.ok) {
      const online = !p.hidden && now() - p.seen < ONLINE_FOR;
      out.friends.push({ ...who, online, playing: online ? p.playing : "" });
    } else {
      (p.asker === me.id ? out.sent : out.requests).push(who);
    }
  }
  return out;
}

function otherId(body, me) {
  if (!Number.isSafeInteger(body.id) || body.id === me.id) refuse("That person isn't on your list.");
  return body.id;
}

const actions = {
  /** The app checking in. Also records what is being played. */
  async sync(db, me, body) {
    const playing = me.hidden ? "" : clean(body.playing, 80);
    await db.prepare("UPDATE people SET seen = ?1, playing = ?2 WHERE id = ?3").bind(now(), playing, me.id).run();
  },

  async add(db, me, body) {
    const code = String(body.code ?? "").toUpperCase().replace(/[^0-9A-Z]/g, "");
    if (code.length !== 8) refuse("Friend codes have 8 letters and numbers, like ABCD-2345.");
    if (code === me.code) refuse("That's your own code. Send it to a friend instead.");
    const { adds } = await db
      .prepare("UPDATE people SET adds = CASE WHEN adds_day = ?1 THEN adds + 1 ELSE 1 END, adds_day = ?1 WHERE id = ?2 RETURNING adds")
      .bind(today(), me.id)
      .first();
    if (adds > ADDS_A_DAY) refuse("That's a lot of friend codes for one day. Try again tomorrow.", 429);
    const them = await db.prepare("SELECT id FROM people WHERE code = ?1").bind(code).first();
    if (!them) refuse("Nobody has that code. Check it with your friend.", 404);
    if (await db.prepare("SELECT 1 FROM blocks WHERE who = ?1 AND whom = ?2").bind(me.id, them.id).first()) {
      refuse("You blocked this person. Unblock them first.");
    }
    for (const id of [me.id, them.id]) {
      const { n } = await db.prepare("SELECT COUNT(*) AS n FROM links WHERE a = ?1 OR b = ?1").bind(id).first();
      if (n >= MAX_LINKS) refuse(id === me.id ? "Your friends list is full." : "That person's friends list is full.");
    }
    // If they already asked, this accepts. Someone who blocked me never sees the request, and I'm not told.
    await db
      .prepare("INSERT INTO links (a, b, asker) VALUES (?1, ?2, ?3) ON CONFLICT (a, b) DO UPDATE SET ok = 1 WHERE asker <> excluded.asker")
      .bind(...pair(me.id, them.id), me.id)
      .run();
  },

  async accept(db, me, body) {
    const id = otherId(body, me);
    const done = await db
      .prepare(
        `UPDATE links SET ok = 1 WHERE a = ?1 AND b = ?2 AND asker = ?3
         AND NOT EXISTS (SELECT 1 FROM blocks WHERE who = ?4 AND whom = ?3)`,
      )
      .bind(...pair(me.id, id), id, me.id)
      .run();
    if (!done.meta.changes) refuse("That request isn't there any more.", 404);
  },

  /** Also declines a request or takes back one I sent. */
  async remove(db, me, body) {
    await db.prepare("DELETE FROM links WHERE a = ?1 AND b = ?2").bind(...pair(me.id, otherId(body, me))).run();
  },

  async block(db, me, body) {
    const id = otherId(body, me);
    const known = await db.prepare("SELECT 1 FROM links WHERE a = ?1 AND b = ?2").bind(...pair(me.id, id)).first();
    if (!known) refuse("That person isn't on your list.", 404);
    await db.batch([
      db.prepare("INSERT OR IGNORE INTO blocks VALUES (?1, ?2)").bind(me.id, id),
      db.prepare("DELETE FROM links WHERE a = ?1 AND b = ?2").bind(...pair(me.id, id)),
    ]);
  },

  async unblock(db, me, body) {
    const id = otherId(body, me);
    const undone = await db.prepare("DELETE FROM blocks WHERE who = ?1 AND whom = ?2").bind(me.id, id).run();
    // Requests they sent while blocked shouldn't suddenly appear.
    if (undone.meta.changes) await db.prepare("DELETE FROM links WHERE a = ?1 AND b = ?2").bind(...pair(me.id, id)).run();
  },

  async rename(db, me, body) {
    me.name = nameFrom(body);
    await db.prepare("UPDATE people SET name = ?1 WHERE id = ?2").bind(me.name, me.id).run();
  },

  async hide(db, me, body) {
    me.hidden = body.on === true ? 1 : 0;
    await db.prepare("UPDATE people SET hidden = ?1, playing = '' WHERE id = ?2").bind(me.hidden, me.id).run();
  },

  async newcode(db, me) {
    me.code = newCode();
    await db.prepare("UPDATE people SET code = ?1 WHERE id = ?2").bind(me.code, me.id).run();
  },

  async leave(db, me) {
    await db.batch([
      db.prepare("DELETE FROM links WHERE a = ?1 OR b = ?1").bind(me.id),
      db.prepare("DELETE FROM blocks WHERE who = ?1 OR whom = ?1").bind(me.id),
      db.prepare("DELETE FROM people WHERE id = ?1").bind(me.id),
    ]);
    return { left: true };
  },
};

async function handle(request, db) {
  const path = new URL(request.url).pathname.slice(1);
  if (request.method === "GET" && path === "") return reply({ ok: "GameDock's friends server is running." });
  if (request.method !== "POST") refuse("Not found.", 404);
  const text = await request.text();
  if (text.length > 2000) refuse("That's too long.", 413);
  let body;
  try {
    body = JSON.parse(text || "{}");
  } catch {
    refuse("That didn't make sense.");
  }
  if (body === null || typeof body !== "object") refuse("That didn't make sense.");

  if (!ready) {
    await db.batch([...TABLES.map((t) => db.prepare(t)), db.prepare("DELETE FROM joins WHERE day < ?1").bind(today())]);
    ready = true;
  }
  if (path === "join") return reply(await join(db, request, body));
  if (!Object.hasOwn(actions, path)) refuse("Not found.", 404);
  const key = (request.headers.get("Authorization") || "").replace(/^Bearer /, "");
  const me = key && (await db.prepare("SELECT * FROM people WHERE secret = ?1").bind(await fingerprint(key)).first());
  if (!me) refuse("The friends server doesn't know this copy of GameDock.", 401);
  return reply((await actions[path](db, me, body)) ?? (await view(db, me)));
}

export default {
  async fetch(request, env) {
    try {
      return await handle(request, env.DB);
    } catch (e) {
      if (e instanceof Refused) return reply({ error: e.message }, e.status);
      console.error(e);
      return reply({ error: "The friends server had a problem. Try again in a minute." }, 500);
    }
  },
};

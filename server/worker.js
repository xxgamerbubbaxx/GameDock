// OneLobby's friends server. Runs as a Cloudflare Worker with a D1 database bound as DB.
//
// It knows a display name, a friend code, who is friends with whom, and what someone is playing
// right now. There are no emails or passwords: each copy of OneLobby holds a random key, and
// only a fingerprint of that key is stored here.
//
// A game that hosts for friends can hand OneLobby a short join code. It is kept only while that
// person is playing, and only their accepted friends get it.
//
// People who want the same friends and settings on every PC can make an account. That adds a few
// settings and nothing about who they are. Another PC joins with a code that works once.
//
// People can be found by their name if their app said so. It asks them first, and finding shows a
// name and nothing else.
//
// Friends can sit together in a lobby: a game, who is ready, and a short chat. Everyone in it sees
// everyone's name. A lobby and its chat are deleted when the last person leaves.

const ONLINE_FOR = 150; // seconds since the app last checked in
const MAX_LINKS = 300;
const ADDS_A_DAY = 40;
const JOINS_A_DAY = 10; // per internet connection
const ACCOUNTS_A_DAY = 10; // per internet connection
const CODES_A_DAY = 30; // tries per internet connection
const PAIR_FOR = 600; // seconds
const FINDS_A_DAY = 400; // per internet connection
const FOUND = 24; // people shown at once
const REVOKED = "https://raw.githubusercontent.com/xxgamerbubbaxx/GameDock/switches/revoked.json";
const LOOK_EVERY = 300; // seconds between looks at that list
const MAX_PCS = 20;
const MAX_SETTINGS = 20000;
const LOBBY_SEATS = 8;
const LOBBIES_A_DAY = 100;
const INVITES_A_DAY = 200;
const SEAT_FOR = 240; // seconds without a sign of life before someone's seat is free again
const INVITE_FOR = 900; // seconds
const LINES = 100; // kept per lobby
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
  // person is empty until someone with an account turns friends on.
  // recovery and pair are fingerprints of codes, like the keys.
  `CREATE TABLE IF NOT EXISTS accounts (
     id INTEGER PRIMARY KEY AUTOINCREMENT, person INTEGER UNIQUE, recovery TEXT NOT NULL UNIQUE, pair TEXT UNIQUE,
     pair_until INTEGER NOT NULL DEFAULT 0, data TEXT NOT NULL DEFAULT '{}', version INTEGER NOT NULL DEFAULT 0)`,
  `CREATE TABLE IF NOT EXISTS pcs (id INTEGER PRIMARY KEY AUTOINCREMENT, secret TEXT NOT NULL UNIQUE, account INTEGER NOT NULL)`,
  `CREATE INDEX IF NOT EXISTS pcs_account ON pcs (account)`,
  // Only people in here can be found by name.
  `CREATE TABLE IF NOT EXISTS findable (person INTEGER PRIMARY KEY)`,
  // The game someone hosts right now. Gone as soon as they stop.
  `CREATE TABLE IF NOT EXISTS hosting (who INTEGER PRIMARY KEY, code TEXT NOT NULL)`,
  // starts counts how often the owner pressed Start, so every app notices once.
  `CREATE TABLE IF NOT EXISTS lobbies (
     id INTEGER PRIMARY KEY AUTOINCREMENT, owner INTEGER NOT NULL, game TEXT NOT NULL DEFAULT '', starts INTEGER NOT NULL DEFAULT 0)`,
  // One seat per person, so nobody is in two lobbies.
  `CREATE TABLE IF NOT EXISTS seats (
     who INTEGER PRIMARY KEY, lobby INTEGER NOT NULL, ready INTEGER NOT NULL DEFAULT 0, joined INTEGER NOT NULL, seen INTEGER NOT NULL)`,
  `CREATE INDEX IF NOT EXISTS seats_lobby ON seats (lobby)`,
  `CREATE TABLE IF NOT EXISTS invites (
     whom INTEGER NOT NULL, lobby INTEGER NOT NULL, asker INTEGER NOT NULL, at INTEGER NOT NULL, PRIMARY KEY (whom, lobby))`,
  // who is 0 for lines like "Ann joined".
  `CREATE TABLE IF NOT EXISTS lines (
     id INTEGER PRIMARY KEY AUTOINCREMENT, lobby INTEGER NOT NULL, who INTEGER NOT NULL, name TEXT NOT NULL, text TEXT NOT NULL, at INTEGER NOT NULL)`,
  `CREATE INDEX IF NOT EXISTS lines_lobby ON lines (lobby, id)`,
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

/** People whose access OneLobby's maker took away. OneLobby Dev keeps the list on GitHub. */
let revoked = { at: 0, ids: new Set() };
async function isRevoked(id) {
  if (now() - revoked.at >= LOOK_EVERY) {
    revoked.at = now(); // also when it fails, so GitHub being down doesn't slow everyone
    try {
      const answer = await fetch(REVOKED, { signal: AbortSignal.timeout(3000) });
      if (answer.status === 404) revoked.ids = new Set();
      else if (answer.ok) revoked.ids = new Set((await answer.json()).ids);
    } catch (e) {
      console.error(e); // the last known list stays
    }
  }
  return revoked.ids.has(id);
}
async function mustBeWelcome(me) {
  if (me && (await isRevoked(me.id))) refuse("OneLobby's maker turned off your access to Friends.", 403);
}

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

function newCode(length = 8) {
  let code = "";
  while (code.length < length) {
    for (const b of crypto.getRandomValues(new Uint8Array(16))) {
      // Bytes past the last full set would make some letters more likely.
      if (b < 248 && code.length < length) code += LETTERS[b % 31];
    }
  }
  return code;
}

const pair = (x, y) => (x < y ? [x, y] : [y, x]);

const newKey = () => [...crypto.getRandomValues(new Uint8Array(32))].map((b) => b.toString(16).padStart(2, "0")).join("");

/** Counts what one internet connection, or one person by their number, does in a day. */
async function limit(db, from, kind, most, text) {
  const ip = typeof from === "number" ? `person ${from}` : from.headers.get("CF-Connecting-IP") || "unknown";
  // One home usually has a whole block of IPv6 addresses.
  const place = await fingerprint(kind + today() + "|" + (ip.includes(":") ? ip.split(":").slice(0, 4).join(":") : ip));
  await db.prepare("DELETE FROM joins WHERE day < ?1").bind(today()).run();
  const { count } = await db
    .prepare("INSERT INTO joins VALUES (?1, ?2, 1) ON CONFLICT (place) DO UPDATE SET count = count + 1 RETURNING count")
    .bind(place, today())
    .first();
  if (count > most) refuse(text, 429);
}

/** Who a key belongs to: a person with friends, an account, both or neither. */
async function whose(db, request) {
  const key = (request.headers.get("Authorization") || "").replace(/^Bearer /, "");
  if (!key) return {};
  const secret = await fingerprint(key);
  const account = await db.prepare("SELECT a.* FROM pcs p JOIN accounts a ON a.id = p.account WHERE p.secret = ?1").bind(secret).first();
  if (account) {
    const me = account.person && (await db.prepare("SELECT * FROM people WHERE id = ?1").bind(account.person).first());
    return { key, secret, account, me };
  }
  return { key, secret, me: await db.prepare("SELECT * FROM people WHERE secret = ?1").bind(secret).first() };
}

async function join(db, request, body) {
  const name = nameFrom(body);
  const { key: own, account, me } = await whose(db, request);
  await mustBeWelcome(me);
  if (account && me) return { key: own, ...(await view(db, me)) };
  await limit(db, request, "", JOINS_A_DAY, "Too many people joined from this connection today. Try again tomorrow.");
  // With an account, the account's own keys are what counts, so nobody ever sees this one.
  const key = newKey();
  const made = await db
    .prepare("INSERT INTO people (code, secret, name, seen) VALUES (?1, ?2, ?3, ?4) RETURNING *")
    .bind(newCode(), await fingerprint(key), name, now())
    .first();
  if (!account) return { key, ...(await view(db, made)) };
  const mine = await db.prepare("UPDATE accounts SET person = ?1 WHERE id = ?2 AND person IS NULL").bind(made.id, account.id).run();
  if (!mine.meta.changes) {
    // Another PC turned friends on at the same moment. Use that one.
    await db.prepare("DELETE FROM people WHERE id = ?1").bind(made.id).run();
    const other = await db.prepare("SELECT p.* FROM accounts a JOIN people p ON p.id = a.person WHERE a.id = ?1").bind(account.id).first();
    if (!other) refuse("That didn't work. Try again.", 409);
    return { key: own, ...(await view(db, other)) };
  }
  return { key: own, ...(await view(db, made)) };
}

const settings = (a) => ({ data: JSON.parse(a.data), version: a.version, friends: !!a.person });
const account = (db, id) => db.prepare("SELECT * FROM accounts WHERE id = ?1").bind(id).first();
const typed = (value) => String(value ?? "").toUpperCase().replace(/[^0-9A-Z]/g, "");

/** Lets the asking PC into an account. Friends made on it before come along. */
async function letIn(db, request, id) {
  const here = await whose(db, request);
  if (here.me && !here.account) {
    const linked = await db.prepare("UPDATE accounts SET person = ?1 WHERE id = ?2 AND person IS NULL").bind(here.me.id, id).run();
    // From now on only the account's keys open this list.
    if (linked.meta.changes) await db.prepare("UPDATE people SET secret = ?1 WHERE id = ?2").bind(await fingerprint(newKey()), here.me.id).run();
    else await merge(db, here.me.id, (await account(db, id)).person);
  }
  const key = newKey();
  await db.batch([
    db.prepare("INSERT INTO pcs (secret, account) VALUES (?1, ?2)").bind(await fingerprint(key), id),
    db.prepare("DELETE FROM pcs WHERE account = ?1 AND id NOT IN (SELECT id FROM pcs WHERE account = ?1 ORDER BY id DESC LIMIT ?2)").bind(id, MAX_PCS),
  ]);
  return { key, ...settings(await account(db, id)) };
}

/** Makes an account on the first PC. */
async function start(db, request) {
  await limit(db, request, "account", ACCOUNTS_A_DAY, "Too many accounts were made from this connection today. Try again tomorrow.");
  const recovery = newCode(20);
  const { id } = await db.prepare("INSERT INTO accounts (recovery) VALUES (?1) RETURNING id").bind(await fingerprint(recovery)).first();
  return { recovery, ...(await letIn(db, request, id)) };
}

/** Joins an account with the code from another PC, or with the recovery code. */
async function use(db, request, body) {
  await limit(db, request, "code", CODES_A_DAY, "Too many codes were tried from this connection today. Try again tomorrow.");
  const code = typed(body.code);
  const print = await fingerprint(code);
  let found = null;
  if (code.length === 8) {
    // Taking the code and using it up is one step, so it can't let two PCs in.
    found = await db.prepare("UPDATE accounts SET pair = NULL WHERE pair = ?1 AND pair_until > ?2 RETURNING id").bind(print, now()).first();
    if (!found) refuse("That code doesn't work. Codes last 10 minutes and work once, so get a new one on your other PC.", 404);
  } else if (code.length === 20) {
    found = await db.prepare("SELECT id FROM accounts WHERE recovery = ?1").bind(print).first();
    if (!found) refuse("That recovery code doesn't belong to an account. Check every letter.", 404);
  } else {
    refuse("Codes have 8 letters and numbers. Recovery codes have 20.");
  }
  return letIn(db, request, found.id);
}

/** Moves one person's friends and blocks to another list of the same person. */
async function merge(db, from, to) {
  if (!to || from === to) return;
  const other = "CASE WHEN a = ?1 THEN b ELSE a END";
  await db.batch([
    db
      .prepare(
        `INSERT INTO links (a, b, asker, ok)
         SELECT MIN(?2, ${other}), MAX(?2, ${other}), CASE WHEN asker = ?1 THEN ?2 ELSE asker END, ok
         FROM links WHERE (a = ?1 OR b = ?1) AND ${other} <> ?2
         ON CONFLICT (a, b) DO UPDATE SET ok = MAX(ok, excluded.ok)`,
      )
      .bind(from, to),
    db.prepare("INSERT OR IGNORE INTO blocks SELECT ?2, whom FROM blocks WHERE who = ?1 AND whom <> ?2").bind(from, to),
    db.prepare("INSERT OR IGNORE INTO blocks SELECT who, ?2 FROM blocks WHERE whom = ?1 AND who <> ?2").bind(from, to),
    // A block on either list counts for both.
    db
      .prepare("DELETE FROM links WHERE (a = ?1 AND b IN (SELECT whom FROM blocks WHERE who = ?1)) OR (b = ?1 AND a IN (SELECT whom FROM blocks WHERE who = ?1))")
      .bind(to),
    ...gone(db, from),
  ]);
}

/** Everything that has to go when a person does. */
const gone = (db, id) => [
  db.prepare("DELETE FROM links WHERE a = ?1 OR b = ?1").bind(id),
  db.prepare("DELETE FROM blocks WHERE who = ?1 OR whom = ?1").bind(id),
  db.prepare("DELETE FROM findable WHERE person = ?1").bind(id),
  db.prepare("UPDATE accounts SET person = NULL WHERE person = ?1").bind(id),
  db.prepare("DELETE FROM hosting WHERE who = ?1").bind(id),
  db.prepare("DELETE FROM seats WHERE who = ?1").bind(id),
  db.prepare("DELETE FROM lines WHERE who = ?1").bind(id),
  db.prepare("DELETE FROM invites WHERE whom = ?1 OR asker = ?1").bind(id),
  db.prepare("DELETE FROM people WHERE id = ?1").bind(id),
  ...tidy(db),
];

/** Frees seats nobody sits in any more, hands lobbies on, and deletes the empty ones. */
const tidy = (db) => [
  db.prepare("DELETE FROM seats WHERE seen < ?1").bind(now() - SEAT_FOR),
  db.prepare(
    `UPDATE lobbies SET owner = (SELECT who FROM seats WHERE lobby = lobbies.id ORDER BY joined, who LIMIT 1)
     WHERE EXISTS (SELECT 1 FROM seats WHERE lobby = lobbies.id) AND NOT EXISTS (SELECT 1 FROM seats WHERE lobby = lobbies.id AND who = lobbies.owner)`,
  ),
  db.prepare("DELETE FROM lobbies WHERE NOT EXISTS (SELECT 1 FROM seats WHERE lobby = lobbies.id)"),
  db.prepare("DELETE FROM lines WHERE NOT EXISTS (SELECT 1 FROM lobbies WHERE id = lines.lobby)"),
  db.prepare("DELETE FROM invites WHERE at < ?1 OR NOT EXISTS (SELECT 1 FROM lobbies WHERE id = invites.lobby)").bind(now() - INVITE_FOR),
];

/** Lobbies friends asked me into. */
const invited = (db, me) =>
  db
    .prepare(
      `SELECT i.lobby AS id, p.name AS name, l.game FROM invites i JOIN lobbies l ON l.id = i.lobby JOIN people p ON p.id = i.asker
       WHERE i.whom = ?1 AND i.at >= ?2 AND EXISTS (SELECT 1 FROM seats WHERE lobby = i.lobby AND seen >= ?3)
       AND NOT EXISTS (SELECT 1 FROM blocks WHERE who = ?1 AND whom = i.asker) ORDER BY i.at DESC LIMIT 10`,
    )
    .bind(me.id, now() - INVITE_FOR, now() - SEAT_FOR);

const seatOf = (db, me) =>
  db.prepare("SELECT s.lobby, s.ready, s.seen, l.owner, l.game, l.starts FROM seats s JOIN lobbies l ON l.id = s.lobby WHERE s.who = ?1").bind(me.id).first();

/** My lobby, or a clear answer when I'm not in one. */
async function mySeat(db, me, owner = false) {
  const seat = await seatOf(db, me);
  if (!seat) refuse("You aren't in a lobby any more.", 404);
  if (owner && seat.owner !== me.id) refuse("Only the person who runs the lobby can do that.", 403);
  return seat;
}

const line = (db, lobby, who, name, text) =>
  db.prepare("INSERT INTO lines (lobby, who, name, text, at) VALUES (?1, ?2, ?3, ?4, ?5)").bind(lobby, who, name, text, now());

async function standUp(db, me) {
  const seat = await seatOf(db, me);
  if (!seat) return;
  await db.batch([db.prepare("DELETE FROM seats WHERE who = ?1").bind(me.id), line(db, seat.lobby, 0, "", `${me.name} left`), ...tidy(db)]);
}

/** Everything the Lobby page shows. */
async function party(db, me, after = 0) {
  let seat = await seatOf(db, me);
  if (seat && now() - seat.seen >= 30) {
    await db.batch([db.prepare("UPDATE seats SET seen = ?1 WHERE who = ?2").bind(now(), me.id), ...tidy(db)]);
    seat = await seatOf(db, me);
  }
  if (!seat) return { party: null, invites: (await invited(db, me).all()).results };
  const from = Number.isSafeInteger(after) && after > 0 ? after : 0;
  const [seats, lines, invites, asked] = await db.batch([
    db.prepare("SELECT p.id, p.name, s.ready FROM seats s JOIN people p ON p.id = s.who WHERE s.lobby = ?1 ORDER BY s.joined, s.who").bind(seat.lobby),
    // Nobody reads what someone they blocked says.
    db
      .prepare(
        `SELECT id, who, name, text, ?4 - at AS ago FROM lines WHERE lobby = ?1 AND id > ?2
         AND NOT EXISTS (SELECT 1 FROM blocks WHERE who = ?3 AND whom = lines.who) ORDER BY id DESC LIMIT ${LINES}`,
      )
      .bind(seat.lobby, from, me.id, now()),
    invited(db, me),
    db.prepare("SELECT whom FROM invites WHERE lobby = ?1 AND at >= ?2").bind(seat.lobby, now() - INVITE_FOR),
  ]);
  return {
    party: {
      id: seat.lobby,
      me: me.id,
      owner: seat.owner,
      game: seat.game,
      starts: seat.starts,
      people: seats.results.map((p) => ({ ...p, ready: !!p.ready })),
      lines: lines.results.reverse(),
      asked: asked.results.map((i) => i.whom),
    },
    invites: invites.results,
  };
}

/** Friends who both said yes, and haven't blocked each other. */
async function areFriends(db, x, y) {
  return !!(await db
    .prepare("SELECT 1 FROM links WHERE a = ?1 AND b = ?2 AND ok = 1 AND NOT EXISTS (SELECT 1 FROM blocks WHERE (who = ?1 AND whom = ?2) OR (who = ?2 AND whom = ?1))")
    .bind(...pair(x, y))
    .first());
}

/** For keys that belong to an account. */
const accountActions = {
  /** Gives the settings, and saves new ones if nobody else did in the meantime. */
  async settings(db, { account: a }, body) {
    let saved = false;
    if (body.data !== undefined) {
      if (body.data === null || typeof body.data !== "object" || Array.isArray(body.data)) refuse("That didn't make sense.");
      const text = JSON.stringify(body.data);
      if (text.length > MAX_SETTINGS) refuse("Those settings are too big to sync.", 413);
      if (!Number.isSafeInteger(body.version)) refuse("That didn't make sense.");
      const done = await db.prepare("UPDATE accounts SET data = ?1, version = version + 1 WHERE id = ?2 AND version = ?3").bind(text, a.id, body.version).run();
      saved = done.meta.changes > 0;
    }
    return { saved, ...settings(await account(db, a.id)) };
  },

  /** A code for one more PC. A new one replaces the last. */
  async pair(db, { account: a }) {
    const code = newCode();
    await db.prepare("UPDATE accounts SET pair = ?1, pair_until = ?2 WHERE id = ?3").bind(await fingerprint(code), now() + PAIR_FOR, a.id).run();
    return { code, seconds: PAIR_FOR };
  },

  async recovery(db, { account: a }) {
    const code = newCode(20);
    await db.prepare("UPDATE accounts SET recovery = ?1 WHERE id = ?2").bind(await fingerprint(code), a.id).run();
    return { code };
  },

  async signout(db, { secret }) {
    await db.prepare("DELETE FROM pcs WHERE secret = ?1").bind(secret).run();
    return { left: true };
  },

  /** For a lost or sold PC. */
  async others(db, { account: a, secret }) {
    const done = await db.batch([
      db.prepare("DELETE FROM pcs WHERE account = ?1 AND secret <> ?2").bind(a.id, secret),
      db.prepare("UPDATE accounts SET pair = NULL WHERE id = ?1").bind(a.id),
    ]);
    return { count: done[0].meta.changes };
  },

  /** Deletes the account with everything in it, on every PC. */
  async forget(db, { account: a }) {
    await db.batch([
      ...(a.person ? gone(db, a.person) : []),
      db.prepare("DELETE FROM pcs WHERE account = ?1").bind(a.id),
      db.prepare("DELETE FROM accounts WHERE id = ?1").bind(a.id),
    ]);
    return { left: true };
  },
};

/** Everything the Friends tab shows. */
async function view(db, me) {
  const [links, blocked, find, invites] = await db.batch([
    db
      .prepare(
        `SELECT p.id, p.name, p.playing, p.hidden, p.seen, l.ok, l.asker, h.code AS room FROM links l
         JOIN people p ON p.id = CASE WHEN l.a = ?1 THEN l.b ELSE l.a END
         LEFT JOIN hosting h ON h.who = p.id
         WHERE (l.a = ?1 OR l.b = ?1) AND NOT EXISTS (SELECT 1 FROM blocks WHERE who = ?1 AND whom = p.id)`,
      )
      .bind(me.id),
    db.prepare("SELECT p.id, p.name FROM blocks b JOIN people p ON p.id = b.whom WHERE b.who = ?1").bind(me.id),
    db.prepare("SELECT 1 FROM findable WHERE person = ?1").bind(me.id),
    invited(db, me),
  ]);
  const out = { name: me.name, code: me.code, hidden: !!me.hidden, find: find.results.length > 0, friends: [], requests: [], sent: [], blocked: blocked.results, invites: invites.results };
  for (const p of links.results) {
    const who = { id: p.id, name: p.name };
    if (p.ok) {
      const online = !p.hidden && now() - p.seen < ONLINE_FOR;
      const playing = online ? p.playing : "";
      out.friends.push({ ...who, online, playing, join: playing && p.room ? p.room : "" });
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
    // Letters and digits only: friends' copies of OneLobby put it on a command line.
    const join = playing && typeof body.join === "string" && /^[0-9A-Za-z]{4,16}$/.test(body.join) ? body.join : "";
    await db.batch([
      db.prepare("UPDATE people SET seen = ?1, playing = ?2 WHERE id = ?3").bind(now(), playing, me.id),
      join
        ? db.prepare("INSERT INTO hosting VALUES (?1, ?2) ON CONFLICT (who) DO UPDATE SET code = excluded.code").bind(me.id, join)
        : db.prepare("DELETE FROM hosting WHERE who = ?1").bind(me.id),
    ]);
  },

  /** With a friend code, or with the number of someone who was found by name. */
  async add(db, me, body) {
    const byName = body.id !== undefined;
    const code = typed(body.code);
    if (byName) otherId(body, me);
    else if (code.length !== 8) refuse("Friend codes have 8 letters and numbers, like ABCD-2345.");
    else if (code === me.code) refuse("That's your own code. Send it to a friend instead.");
    const { adds } = await db
      .prepare("UPDATE people SET adds = CASE WHEN adds_day = ?1 THEN adds + 1 ELSE 1 END, adds_day = ?1 WHERE id = ?2 RETURNING adds")
      .bind(today(), me.id)
      .first();
    if (adds > ADDS_A_DAY) refuse("That's a lot of friend codes for one day. Try again tomorrow.", 429);
    const them = byName
      ? await db.prepare("SELECT person AS id FROM findable WHERE person = ?1").bind(body.id).first()
      : await db.prepare("SELECT id FROM people WHERE code = ?1").bind(code).first();
    if (!them) refuse(byName ? "That person can't be found any more." : "Nobody has that code. Check it with your friend.", 404);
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

  /** People by name. Without a name, a few at random. Never says who is online or what they play. */
  async find(db, me, body, request) {
    await limit(db, request, "find", FINDS_A_DAY, "That's a lot of searching for one day. Try again tomorrow.");
    const words = clean(body.name, 24);
    const { results } = await db
      .prepare(
        `SELECT p.id, p.name FROM findable f JOIN people p ON p.id = f.person
         WHERE p.id <> ?1 AND p.name LIKE ?2 ESCAPE '!'
         AND NOT EXISTS (SELECT 1 FROM blocks WHERE (who = ?1 AND whom = p.id) OR (who = p.id AND whom = ?1))
         AND NOT EXISTS (SELECT 1 FROM links WHERE (a = ?1 AND b = p.id) OR (a = p.id AND b = ?1))
         ORDER BY ${words ? "LENGTH(p.name), p.name" : "RANDOM()"} LIMIT ?3`,
      )
      .bind(me.id, `%${words.replace(/[!%_]/g, "!$&")}%`, FOUND)
      .all();
    await isRevoked(0); // refreshes the list when it is old
    return { people: results.filter((p) => !revoked.ids.has(p.id)) };
  },

  /** The name behind a friend code, for OneLobby Dev. */
  async who(db, me, body, request) {
    await limit(db, request, "find", FINDS_A_DAY, "That's a lot of searching for one day. Try again tomorrow.");
    const them = await db.prepare("SELECT id, name FROM people WHERE code = ?1").bind(typed(body.code)).first();
    if (!them) refuse("Nobody has that code.", 404);
    return { people: [them] };
  },

  async findable(db, me, body) {
    const text = body.on === true ? "INSERT OR IGNORE INTO findable VALUES (?1)" : "DELETE FROM findable WHERE person = ?1";
    await db.prepare(text).bind(me.id).run();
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
    const known = await db
      .prepare("SELECT 1 FROM links WHERE a = ?1 AND b = ?2 UNION SELECT 1 FROM findable WHERE person = ?3")
      .bind(...pair(me.id, id), id)
      .first();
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
    await db.batch([
      db.prepare("UPDATE people SET hidden = ?1, playing = '' WHERE id = ?2").bind(me.hidden, me.id),
      db.prepare("DELETE FROM hosting WHERE who = ?1").bind(me.id),
    ]);
  },

  async newcode(db, me) {
    me.code = newCode();
    await db.prepare("UPDATE people SET code = ?1 WHERE id = ?2").bind(me.code, me.id).run();
  },

  async leave(db, me) {
    await standUp(db, me);
    await db.batch(gone(db, me.id));
    return { left: true };
  },

  // ---------------------------------------------------------------- lobbies

  /** The app looking at its lobby. */
  party: (db, me, body) => party(db, me, body.after),

  async partymake(db, me, body) {
    await limit(db, me.id, "lobby", LOBBIES_A_DAY, "That's a lot of lobbies for one day. Try again tomorrow.");
    await standUp(db, me);
    const { id } = await db.prepare("INSERT INTO lobbies (owner, game) VALUES (?1, ?2) RETURNING id").bind(me.id, clean(body.game, 80)).first();
    await db.batch([
      db.prepare("INSERT INTO seats (who, lobby, joined, seen) VALUES (?1, ?2, ?3, ?3) ON CONFLICT (who) DO UPDATE SET lobby = excluded.lobby, ready = 0, joined = excluded.joined, seen = excluded.seen").bind(me.id, id, now()),
      line(db, id, 0, "", `${me.name} made this lobby`),
    ]);
    return party(db, me);
  },

  async partyinvite(db, me, body) {
    const id = otherId(body, me);
    const seat = await mySeat(db, me);
    if (!(await areFriends(db, me.id, id))) refuse("You can only invite your friends.", 403);
    if (await db.prepare("SELECT 1 FROM seats WHERE who = ?1 AND lobby = ?2").bind(id, seat.lobby).first()) refuse("They're already here.");
    await limit(db, me.id, "invite", INVITES_A_DAY, "That's a lot of invites for one day. Try again tomorrow.");
    // Asking again only counts once the last invite ran out or was turned down.
    await db.batch([
      db.prepare("DELETE FROM invites WHERE at < ?1").bind(now() - INVITE_FOR),
      db.prepare("INSERT OR IGNORE INTO invites VALUES (?1, ?2, ?3, ?4)").bind(id, seat.lobby, me.id, now()),
    ]);
    return party(db, me);
  },

  async partyjoin(db, me, body) {
    if (!Number.isSafeInteger(body.id)) refuse("That didn't make sense.");
    await db.batch(tidy(db));
    const asked = await db.prepare("SELECT 1 FROM invites WHERE whom = ?1 AND lobby = ?2").bind(me.id, body.id).first();
    const clash = await db
      .prepare("SELECT 1 FROM seats s JOIN blocks b ON (b.who = ?1 AND b.whom = s.who) OR (b.who = s.who AND b.whom = ?1) WHERE s.lobby = ?2")
      .bind(me.id, body.id)
      .first();
    if (!asked || clash) refuse("That lobby isn't there any more.", 404);
    const mine = await seatOf(db, me);
    if (mine?.lobby === body.id) return party(db, me);
    // The count and the seat go in one step, so two people can't both take the last one.
    const { results } = await db.prepare("SELECT COUNT(*) AS n FROM seats WHERE lobby = ?1").bind(body.id).all();
    if (results[0].n >= LOBBY_SEATS) refuse("That lobby is full.", 409);
    await standUp(db, me);
    const sat = await db
      .prepare(
        `INSERT INTO seats (who, lobby, joined, seen) SELECT ?1, ?2, ?3, ?3
         WHERE (SELECT COUNT(*) FROM seats WHERE lobby = ?2) < ?4 AND EXISTS (SELECT 1 FROM lobbies WHERE id = ?2)`,
      )
      .bind(me.id, body.id, now(), LOBBY_SEATS)
      .run();
    if (!sat.meta.changes) refuse("That lobby is full.", 409);
    await db.batch([db.prepare("DELETE FROM invites WHERE whom = ?1 AND lobby = ?2").bind(me.id, body.id), line(db, body.id, 0, "", `${me.name} joined`)]);
    return party(db, me);
  },

  /** Turns an invite down. The person who asked isn't told. */
  async partyno(db, me, body) {
    if (!Number.isSafeInteger(body.id)) refuse("That didn't make sense.");
    await db.prepare("DELETE FROM invites WHERE whom = ?1 AND lobby = ?2").bind(me.id, body.id).run();
    return party(db, me);
  },

  async partyleave(db, me) {
    await standUp(db, me);
    return party(db, me);
  },

  async partyready(db, me, body) {
    await mySeat(db, me);
    await db.prepare("UPDATE seats SET ready = ?1 WHERE who = ?2").bind(body.on === true ? 1 : 0, me.id).run();
    return party(db, me, body.after);
  },

  /** Another game. Everyone says again whether they're ready. */
  async partygame(db, me, body) {
    const seat = await mySeat(db, me, true);
    const game = clean(body.game, 80);
    if (game !== seat.game) {
      await db.batch([
        db.prepare("UPDATE lobbies SET game = ?1 WHERE id = ?2").bind(game, seat.lobby),
        db.prepare("UPDATE seats SET ready = 0 WHERE lobby = ?1").bind(seat.lobby),
        line(db, seat.lobby, 0, "", game ? `${me.name} picked ${game}` : `${me.name} cleared the game`),
      ]);
    }
    return party(db, me, body.after);
  },

  async partystart(db, me, body) {
    const seat = await mySeat(db, me, true);
    if (!seat.game) refuse("Pick a game first.");
    await db.batch([
      db.prepare("UPDATE lobbies SET starts = starts + 1 WHERE id = ?1").bind(seat.lobby),
      db.prepare("UPDATE seats SET ready = 0 WHERE lobby = ?1").bind(seat.lobby),
      line(db, seat.lobby, 0, "", `${me.name} started ${seat.game}`),
    ]);
    return party(db, me, body.after);
  },

  async partysay(db, me, body) {
    const seat = await mySeat(db, me);
    const text = clean(typeof body.text === "string" ? body.text.replace(/\s+/g, " ") : "", 300);
    if (!text) refuse("Type something first.");
    const { n } = await db.prepare("SELECT COUNT(*) AS n FROM lines WHERE lobby = ?1 AND who = ?2 AND at > ?3").bind(seat.lobby, me.id, now() - 10).first();
    if (n >= 8) refuse("Slow down a little.", 429);
    await db.batch([
      line(db, seat.lobby, me.id, me.name, text),
      db.prepare(`DELETE FROM lines WHERE lobby = ?1 AND id NOT IN (SELECT id FROM lines WHERE lobby = ?1 ORDER BY id DESC LIMIT ${LINES})`).bind(seat.lobby),
    ]);
    return party(db, me, body.after);
  },

  async partykick(db, me, body) {
    const id = otherId(body, me);
    const seat = await mySeat(db, me, true);
    const them = await db.prepare("SELECT p.name FROM seats s JOIN people p ON p.id = s.who WHERE s.who = ?1 AND s.lobby = ?2").bind(id, seat.lobby).first();
    if (!them) refuse("They already left.", 404);
    await db.batch([
      db.prepare("DELETE FROM seats WHERE who = ?1").bind(id),
      db.prepare("DELETE FROM invites WHERE whom = ?1 AND lobby = ?2").bind(id, seat.lobby),
      line(db, seat.lobby, 0, "", `${them.name} was taken out`),
    ]);
    return party(db, me, body.after);
  },
};

async function handle(request, db) {
  const path = new URL(request.url).pathname.slice(1);
  if (request.method === "GET" && path === "") return reply({ ok: "OneLobby's friends server is running." });
  if (request.method !== "POST") refuse("Not found.", 404);
  const text = await request.text();
  if (text.length > (path === "settings" ? MAX_SETTINGS + 2000 : 2000)) refuse("That's too long.", 413);
  let body;
  try {
    body = JSON.parse(text || "{}");
  } catch {
    refuse("That didn't make sense.");
  }
  if (body === null || typeof body !== "object") refuse("That didn't make sense.");

  if (!ready) {
    await db.batch([...TABLES.map((t) => db.prepare(t)), db.prepare("DELETE FROM joins WHERE day < ?1").bind(today()), ...tidy(db)]);
    ready = true;
  }
  if (path === "join") return reply(await join(db, request, body));
  if (path === "start") return reply(await start(db, request));
  if (path === "use") return reply(await use(db, request, body));
  const forAccount = Object.hasOwn(accountActions, path);
  if (!forAccount && !Object.hasOwn(actions, path)) refuse("Not found.", 404);
  const here = await whose(db, request);
  if (forAccount ? !here.account : !here.me && !here.account) refuse("The friends server doesn't know this copy of OneLobby.", 401);
  if (forAccount) return reply(await accountActions[path](db, here, body));
  // Signed in, but friends was never turned on or was turned off on another PC.
  if (!here.me) refuse("Friends is off for this account.", 409);
  // Everyone can always leave, or stop being found.
  if (path !== "leave" && path !== "findable") await mustBeWelcome(here.me);
  return reply((await actions[path](db, here.me, body, request)) ?? (await view(db, here.me)));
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

// Tries the friends server against a real SQLite database in memory: node server/test.mjs
// Needs Node 22.5 or newer and nothing else.
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import worker from "./worker.js";

/** The few parts of Cloudflare D1 that the server uses. */
function d1() {
  const db = new DatabaseSync(":memory:");
  const statement = (sql, values = []) => ({
    bind: (...v) => statement(sql, v),
    all() {
      const s = db.prepare(sql);
      const rows = /^\s*(SELECT|WITH)|RETURNING/i.test(sql) ? s.all(...values) : [];
      const changes = rows.length && /RETURNING/i.test(sql) ? rows.length : /^\s*(SELECT|WITH)/i.test(sql) ? 0 : Number(s.run(...values).changes);
      return { results: rows, meta: { changes } };
    },
    async run() {
      return this.all();
    },
    async first() {
      return this.all().results[0] ?? null;
    },
  });
  return {
    prepare: (sql) => statement(sql),
    async batch(list) {
      db.exec("BEGIN");
      try {
        const out = list.map((s) => s.all());
        db.exec("COMMIT");
        return out;
      } catch (e) {
        db.exec("ROLLBACK");
        throw e;
      }
    },
  };
}

const env = { DB: d1() };
async function call(path, body = {}, key) {
  const headers = { "CF-Connecting-IP": "203.0.113.7", ...(key ? { Authorization: `Bearer ${key}` } : {}) };
  const answer = await worker.fetch(new Request(`https://x/${path}`, { method: "POST", headers, body: JSON.stringify(body) }), env);
  return { status: answer.status, ...(await answer.json()) };
}
const friendOf = (view, name) => view.friends.find((p) => p.name === name);

const ann = await call("join", { name: "Ann" });
const bo = await call("join", { name: "Bo" });
const cy = await call("join", { name: "Cy" });
assert.equal(ann.key.length, 64);

// Ann and Bo are friends. Cy only asked.
await call("add", { code: bo.code }, ann.key);
await call("add", { code: ann.code }, bo.key);
await call("add", { code: ann.code }, cy.key);
assert.deepEqual(friendOf(await call("sync", { playing: "" }, bo.key), "Ann"), { id: 1, name: "Ann", online: true, playing: "", join: "" });

// Hosting: the friend gets the code, and nobody else does.
await call("sync", { playing: "My Game", join: "424242" }, ann.key);
let seen = await call("sync", { playing: "" }, bo.key);
assert.deepEqual(friendOf(seen, "Ann"), { id: 1, name: "Ann", online: true, playing: "My Game", join: "424242" });
const stranger = await call("sync", { playing: "" }, cy.key);
assert.equal(JSON.stringify(stranger).includes("424242"), false, "someone who only asked sees no code");
assert.equal(JSON.stringify(await call("sync", { playing: "My Game", join: "424242" }, ann.key)).includes("424242"), false, "my own view doesn't repeat it");

// A new code replaces the old one.
await call("sync", { playing: "My Game", join: "111222" }, ann.key);
assert.equal(friendOf(await call("sync", {}, bo.key), "Ann").join, "111222");

// Anything but letters and digits is dropped, and so is the code that was there.
for (const join of ["4242 -exec", '42"42', "123", "12345678901234567", 424242, null, { a: 1 }, "42\n42", "４２４２４２"]) {
  await call("sync", { playing: "My Game", join: "424242" }, ann.key);
  await call("sync", { playing: "My Game", join }, ann.key);
  assert.equal(friendOf(await call("sync", {}, bo.key), "Ann").join, "", JSON.stringify(join));
}

// No game, no code. An older OneLobby that sends no code clears it too.
await call("sync", { playing: "My Game", join: "424242" }, ann.key);
await call("sync", { playing: "", join: "424242" }, ann.key);
assert.equal(friendOf(await call("sync", {}, bo.key), "Ann").join, "");
await call("sync", { playing: "My Game", join: "424242" }, ann.key);
await call("sync", { playing: "My Game" }, ann.key);
assert.deepEqual(friendOf(await call("sync", {}, bo.key), "Ann"), { id: 1, name: "Ann", online: true, playing: "My Game", join: "" });

// Appearing offline hides it at once, and it stays gone afterwards.
await call("sync", { playing: "My Game", join: "424242" }, ann.key);
await call("hide", { on: true }, ann.key);
assert.deepEqual(friendOf(await call("sync", {}, bo.key), "Ann"), { id: 1, name: "Ann", online: false, playing: "", join: "" });
await call("sync", { playing: "My Game", join: "424242" }, ann.key);
await call("hide", { on: false }, ann.key);
assert.equal(friendOf(await call("sync", {}, bo.key), "Ann").join, "");

// Removing or blocking a friend ends it for them.
await call("sync", { playing: "My Game", join: "424242" }, ann.key);
await call("block", { id: 2 }, ann.key);
assert.equal(JSON.stringify(await call("sync", {}, bo.key)).includes("424242"), false);

// Turning friends off deletes the code with everything else.
assert.equal((await call("leave", {}, ann.key)).left, true);
assert.equal((await env.DB.prepare("SELECT COUNT(*) AS n FROM hosting").first()).n, 0);
assert.equal((await call("sync", {}, ann.key)).status, 401);

// ---------------------------------------------------------------- lobbies
const dee = await call("join", { name: "Dee" });
const eli = await call("join", { name: "Eli" });
const fay = await call("join", { name: "Fay" });
const idOf = async (code) => (await env.DB.prepare("SELECT id FROM people WHERE code = ?1").bind(code).first()).id;
const [deeId, eliId, fayId] = [await idOf(dee.code), await idOf(eli.code), await idOf(fay.code)];
const befriend = async (x, y) => (await call("add", { code: y.code }, x.key), await call("add", { code: x.code }, y.key));
await befriend(dee, eli);
await befriend(eli, fay);

assert.deepEqual(await call("party", {}, dee.key), { status: 200, party: null, invites: [] });
assert.equal((await call("partysay", { text: "hi" }, dee.key)).status, 404);
let room = (await call("partymake", { game: "My Game" }, dee.key)).party;
assert.deepEqual([room.game, room.owner, room.people], ["My Game", deeId, [{ id: deeId, name: "Dee", ready: false }]]);

// Only friends can be asked, and only people who were asked get in.
assert.equal((await call("partyinvite", { id: fayId }, dee.key)).status, 403);
assert.equal((await call("partyjoin", { id: room.id }, eli.key)).status, 404);
assert.deepEqual((await call("partyinvite", { id: eliId }, dee.key)).party.asked, [eliId]);
assert.deepEqual((await call("sync", {}, eli.key)).invites, [{ id: room.id, name: "Dee", game: "My Game" }], "it comes with the friends list");
assert.equal((await call("partyjoin", { id: room.id }, fay.key)).status, 404, "someone else's invite");
let both = await call("partyjoin", { id: room.id }, eli.key);
assert.deepEqual([both.party.people.map((p) => p.name), both.invites], [["Dee", "Eli"], []]);

// Ready, chat, and only new lines when asked for those.
assert.equal((await call("partyready", { on: true }, eli.key)).party.people[1].ready, true);
const said = await call("partysay", { text: "  hello\nthere\u202e " }, eli.key);
const last = said.party.lines.at(-1);
assert.deepEqual([last.who, last.name, last.text], [eliId, "Eli", "hello there"]);
assert.deepEqual((await call("party", { after: last.id }, dee.key)).party.lines, []);
assert.equal((await call("partysay", { text: " " }, eli.key)).status, 400);
for (let i = 0; i < 7; i++) assert.equal((await call("partysay", { text: `${i}` }, eli.key)).status, 200);
assert.equal((await call("partysay", { text: "too fast" }, eli.key)).status, 429);

// Only the owner picks and starts, and a new game asks everyone again.
for (const [path, body] of [["partygame", { game: "X" }], ["partystart", {}], ["partykick", { id: deeId }]]) assert.equal((await call(path, body, eli.key)).status, 403, path);
room = (await call("partygame", { game: "Other" }, dee.key)).party;
assert.deepEqual([room.game, room.people.some((p) => p.ready)], ["Other", false]);
assert.equal((await call("partystart", {}, dee.key)).party.starts, 1);
await call("partygame", { game: "" }, dee.key);
assert.equal((await call("partystart", {}, dee.key)).status, 400);

// Eli can ask a friend of their own. A blocked person's words don't show, and they can't sit down together.
await call("partyinvite", { id: fayId }, eli.key);
await env.DB.prepare("INSERT INTO blocks VALUES (?1, ?2)").bind(fayId, deeId).run();
assert.equal((await call("partyjoin", { id: room.id }, fay.key)).status, 404);
await env.DB.prepare("DELETE FROM blocks").run();
assert.equal((await call("partyjoin", { id: room.id }, fay.key)).party.people.length, 3);
await call("partysay", { text: "from dee" }, dee.key);
await env.DB.prepare("INSERT INTO blocks VALUES (?1, ?2)").bind(fayId, deeId).run();
assert.equal(JSON.stringify((await call("party", {}, fay.key)).party.lines).includes("from dee"), false);
await env.DB.prepare("DELETE FROM blocks").run();

// Taken out means out, until someone asks again.
await call("partykick", { id: fayId }, dee.key);
assert.equal((await call("party", {}, fay.key)).party, null);
assert.equal((await call("partyjoin", { id: room.id }, fay.key)).status, 404);

// The lobby goes to the next person when its owner leaves or disappears, and is gone with the last one.
await call("partyleave", {}, dee.key);
assert.equal((await call("party", {}, eli.key)).party.owner, eliId);
await call("partyinvite", { id: deeId }, eli.key);
await call("partyno", { id: room.id }, dee.key);
assert.deepEqual((await call("party", {}, dee.key)).invites, []);
await call("partyinvite", { id: deeId }, eli.key);
await call("partyjoin", { id: room.id }, dee.key);
await env.DB.prepare("UPDATE seats SET seen = 0 WHERE who = ?1").bind(eliId).run();
await env.DB.prepare("UPDATE seats SET seen = seen - 60 WHERE who = ?1").bind(deeId).run();
room = (await call("party", {}, dee.key)).party;
assert.deepEqual([room.owner, room.people.length], [deeId, 1]);
await call("partyinvite", { id: eliId }, dee.key);
await call("partymake", { game: "New" }, dee.key);
assert.deepEqual((await call("party", {}, eli.key)).invites, [], "an empty lobby's invites are gone");
assert.equal((await call("leave", {}, dee.key)).left, true);
for (const t of ["lobbies", "seats", "invites", "lines"]) assert.equal((await env.DB.prepare(`SELECT COUNT(*) AS n FROM ${t}`).first()).n, 0, t);

// Eight seats.
const host = await call("join", { name: "Host" });
await env.DB.prepare("DELETE FROM joins").run();
room = (await call("partymake", { game: "Big" }, host.key)).party;
for (let i = 0; i < 8; i++) {
  const p = await call("join", { name: `P${i}` });
  await befriend(host, p);
  await call("partyinvite", { id: await idOf(p.code) }, host.key);
  assert.equal((await call("partyjoin", { id: room.id }, p.key)).status, i < 7 ? 200 : 409, `seat ${i}`);
}

console.log("friends server: all checks passed");

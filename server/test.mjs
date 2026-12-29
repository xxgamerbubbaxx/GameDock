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

console.log("friends server: all checks passed");

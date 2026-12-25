"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("fs"), os = require("os"), path = require("path");
const { Store, KEEP_PLAYED } = require("../host/store.js");

const v = (n) => ({ url: "u:" + n, title: n });
const names = (s) => s.items.map((x) => x.title).join("");
const make = (list, cur) => {
  const s = new Store();
  s.add([...list].map(v), "end");
  if (cur) s.setCurrent(s.items.find((x) => x.title === cur).key);
  return s;
};
const key = (s, t) => s.items.find((x) => x.title === t).key;

test("adding never removes anything", () => {
  const s = make("abc", "b");
  s.add([v("x")], "next");
  assert.equal(names(s), "abxc");
  s.add([v("y")], "end");
  assert.equal(names(s), "abxcy");
});

test("a batch keeps its order, next and end", () => {
  const s = make("ab", "a");
  s.add("xyz".split("").map(v), "next");
  assert.equal(names(s), "axyzb");
});

test("the same link twice is one entry; 'next' moves the waiting one", () => {
  const s = make("abcd", "a");
  s.add([v("d")], "end");
  assert.equal(names(s), "abcd");
  s.add([v("d")], "next");
  assert.equal(names(s), "adbc");
});

test("something already played moves when it is queued again", () => {
  const s = make("abc", "c");
  s.items[0].played = true;
  s.add([v("a")], "end");
  assert.equal(names(s), "bca");
  assert.equal(s.items[2].played, false);
  s.add([v("b")], "next");
  assert.equal(names(s), "cba");
});

test("the one on screen is not added again, however it is asked for", () => {
  const s = make("abc", "b");
  for (const where of ["next", "end"]) {
    assert.equal(s.add([v("b")], where)[0].key, s.current);
    assert.equal(names(s), "abc");
  }
  s.follow(key(s, "a"), [v("b"), v("c"), v("d")]);
  assert.equal(names(s), "adbc");
});

test("adding to a list that has not started goes to the top for next", () => {
  const s = make("ab");
  s.add([v("x")], "next");
  assert.equal(names(s), "xab");
});

test("remove, clear and shuffle can be undone, keeping later additions", () => {
  const s = make("abcd", "b");
  s.remove(key(s, "c"));
  s.add([v("n")], "end");
  assert.equal(names(s), "abdn");
  assert.equal(s.undo(), "remove");
  assert.equal(names(s), "abcdn");
  assert.equal(s.undo(), "");

  assert.equal(s.clear(true), 4);
  assert.equal(names(s), "b");
  s.undo();
  assert.equal(names(s), "abcdn");
  assert.equal(s.get(s.current).title, "b");

  s.shuffle(() => 0);
  assert.equal(names(s).slice(0, 2), "ab");
  assert.notEqual(names(s), "abcdn");
  s.undo();
  assert.equal(names(s), "abcdn");
});

test("clear with nothing on screen empties the list, and comes back", () => {
  const s = make("abc", "b");
  s.clear(false);
  assert.equal(s.items.length, 0);
  s.undo();
  assert.equal(names(s), "abc");
});

test("removing the one on screen leaves the next one next", () => {
  const s = make("abc", "b");
  s.remove(key(s, "b"));
  assert.equal(s.after(true).title, "c");
  const t = make("abc", "a");
  t.remove(key(t, "a"));
  assert.equal(t.after(true).title, "b");
});

test("move lands in front of the target and never above the one on screen", () => {
  const s = make("abcde", "b");
  s.move(key(s, "e"), key(s, "c"));
  assert.equal(names(s), "abecd");
  s.move(key(s, "e"), null);
  assert.equal(names(s), "abcde");
  s.move(key(s, "d"), key(s, "a"));
  assert.equal(names(s), "abdce");
  assert.equal(s.move(s.current, null), false);
});

test("repeat", () => {
  const s = make("ab", "b");
  assert.equal(s.after(false), null);
  s.repeat = "all";
  assert.equal(s.after(false).title, "a");
  s.repeat = "one";
  assert.equal(s.after(false).title, "b");
  s.repeat = "one"; s.setCurrent(key(s, "a"));
  assert.equal(s.after(true).title, "b");
});

test("played entries are capped, upcoming ones are not", () => {
  const s = new Store();
  s.add(Array.from({ length: 200 }, (_, i) => v("n" + i)), "end");
  s.setCurrent(s.items[100].key);
  assert.equal(s.at, KEEP_PLAYED);
  assert.equal(s.upcoming().length, 99);
});

test("the list survives a restart, and a broken file does not throw", () => {
  const f = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "mpvb-")), "list.json");
  const s = new Store(f);
  s.add("abc".split("").map(v), "end");
  s.setCurrent(key(s, "b"), 42);
  s.volume = 70; s.save();
  const t = new Store(f);
  assert.equal(names(t), "abc");
  assert.equal(t.get(t.current).title, "b");
  assert.equal(t.pos, 42);
  assert.equal(t.volume, 70);
  fs.writeFileSync(f, "{broken");
  assert.equal(new Store(f).items.length, 0);
});

test("the rest of a playlist lands behind its first entry, whatever came in between", () => {
  const s = make("ab", "a");
  const [first] = s.add([v("p")], "next");
  s.add([v("z")], "end");
  s.follow(first.key, "pqrb".split("").map(v));
  assert.equal(names(s), "apqrbz");
});

test("after the list runs out, play goes to what was added since, or starts the last one over", () => {
  const s = make("ab", "b");
  s.pos = 30;
  assert.deepEqual([s.resume().item.title, s.resume().pos], ["b", 30]);
  s.finish();
  assert.deepEqual([s.resume().item.title, s.resume().pos], ["b", 0]);
  s.add([v("c")], "end");
  assert.equal(s.resume().item.title, "c");
  s.setCurrent(key(s, "c"));
  assert.equal(s.done, false);
});

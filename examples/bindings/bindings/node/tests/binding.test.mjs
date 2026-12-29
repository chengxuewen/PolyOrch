import assert from "node:assert/strict";
import { abiVersion, score } from "../src/index.mjs";

assert.equal(abiVersion(), 1);
assert.equal(score("polyglot", 150), 2966450979);
assert.equal(score("polyglot", 50), 2966450929);
assert.equal(score("polyglot", -5), 2966450879);
assert.equal(score("", -5), 2166136261);
assert.equal(score(null, -5), 2166136261);
assert.equal(score("café", 150), 2821410989);
assert.throws(() => score(42, 1), TypeError);
assert.throws(() => score("x", 1.5), TypeError);
assert.throws(() => score("bad\0label", 0), RangeError);
console.log("node_binding test: ok");

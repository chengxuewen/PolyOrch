import assert from "node:assert/strict";
import { abiVersion, score } from "../src/index.mjs";

const abi = abiVersion();
const value = score("polyglot", 150);
assert.equal(abi, 1);
assert.equal(value, 2966450979);
assert.equal(score("", -5), 2166136261);
assert.equal(score(null, -5), 2166136261);
assert.equal(score("café", 150), 2821410989);
console.log(`polyglot_core: abi=${abi} score=${value}`);

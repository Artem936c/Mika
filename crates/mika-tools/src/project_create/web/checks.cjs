"use strict";
const assert = require("node:assert/strict");
const {firstStop, results, visible, ENABLE_FILTER} = require("./results.js");

const before = results("before");
const after = results("after");
assert.equal(before.length, 48);
assert.equal(after.length, 48);
assert.equal(new Set(before.map(row => row.id)).size, 48);
assert.deepEqual(before.filter(row => row.failed).map(row => row.id), ["hold_is_not_double"]);
assert.equal(after.filter(row => row.failed).length, 0);
assert.equal(firstStop("D0 D65 D120 U400", false), 65);
assert.equal(firstStop("D0 D65 D120 U400", true), -1);
assert.equal(firstStop("D0 U150 D600", true), 600);
assert.equal(firstStop("D0 U150 D601", true), -1);
assert.equal(visible(before, false).length, 48);
assert.equal(visible(results("empty"), false).length, 0);
if (ENABLE_FILTER || process.argv.includes("--require-filter")) {
  assert.equal(visible(before, true).length, 1);
  assert.equal(visible(after, true).length, 0);
  assert.equal(visible(after, false).length, 48);
}
console.log("47/48 → 48/48 · empty ✓ · filter " + (ENABLE_FILTER ? "✓" : "off"));

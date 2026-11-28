import assert from "node:assert/strict";
import { test } from "node:test";
import { initialSelection } from "../web/initial-selection.js";

const file = "src/処理 sample.cpp";
const root = { id: file, file_path: file };
const outer = {
  id: "Example",
  parent: root.id,
  file_path: file,
  span: { start_line: 1, end_line: 6, end_col: 2, start_byte: 0, end_byte: 80 },
};
const inner = {
  id: "Example::method",
  parent: outer.id,
  file_path: file,
  span: { start_line: 3, end_line: 5, end_col: 0, start_byte: 20, end_byte: 60 },
};
const nodes = [root, outer, inner, { ...inner, file_path: "other.cpp" }];

test("selects the innermost definition on the requested line", () => {
  assert.equal(initialSelection(nodes, root, 1), outer);
  assert.equal(initialSelection(nodes, root, 4), inner);
  assert.equal(initialSelection(nodes, root, 5), outer);
});

test("uses the file node for a file-only selection or a line outside definitions", () => {
  assert.equal(initialSelection(nodes, root, 0), root);
  assert.equal(initialSelection(nodes, root, 7), root);
  assert.equal(initialSelection(nodes, undefined, 4), undefined);
});

test("breaks ties by start position and then ID", () => {
  const later = { ...inner, id: "A", span: { ...inner.span, start_byte: 21, end_byte: 61 } };
  const sameRange = { ...inner, id: "B" };
  assert.equal(initialSelection([...nodes, later, sameRange], root, 4), sameRange);
});

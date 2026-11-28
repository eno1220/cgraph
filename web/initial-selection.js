export function initialSelection(nodes, root, line) {
  if (!root || !Number.isSafeInteger(line) || line < 1) return root;

  const matches = nodes.filter(node => {
    if (!node.parent || node.file_path !== root.file_path) return false;
    const { start_line, end_line, end_col } = node.span;
    const lastLine = end_col === 0 && end_line > start_line ? end_line - 1 : end_line;
    return start_line <= line && line <= lastLine;
  });
  // Prefer the smallest definition, then the first position and stable ID.
  matches.sort((a, b) => {
    const aSize = a.span.end_byte - a.span.start_byte;
    const bSize = b.span.end_byte - b.span.start_byte;
    return aSize - bSize || a.span.start_byte - b.span.start_byte ||
      Number(a.id > b.id) - Number(a.id < b.id);
  });
  return matches[0] ?? root;
}

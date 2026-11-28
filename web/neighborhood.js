// File focus works at file granularity. Type focus groups the type's own members.
export function neighborhood(graph, nodes, fileRoots, root, depth, enabled) {
  const fileFocus = !root.parent;
  const aliases = new Map();
  if (!fileFocus) {
    const pending = [...root.children];
    while (pending.length) {
      const id = pending.pop();
      if (aliases.has(id)) continue;
      aliases.set(id, root.id);
      for (const child of nodes.get(id)?.children ?? []) pending.push(child);
    }
  }
  const project = fileFocus
    ? id => fileRoots.get(nodes.get(id)?.file_path) ?? id
    : id => aliases.get(id) ?? id;

  const neighbors = new Map();
  const edges = [];
  function connect(from, to) {
    if (!neighbors.has(from)) neighbors.set(from, new Set());
    neighbors.get(from).add(to);
  }

  for (const edge of graph.edges) {
    if (!enabled.has(edge.kind)) continue;
    const from = project(edge.from);
    const to = project(edge.to);
    const groupedLoop = from === to && (from !== edge.from || to !== edge.to);
    if (fileFocus || !groupedLoop) edges.push(fileFocus ? edge : { from, to, kind: edge.kind });
    if (from !== to) {
      connect(from, to);
      connect(to, from);
    }
  }

  const found = new Set([root.id]);
  let frontier = [root.id];
  for (let hop = 0; hop < depth && frontier.length; hop++) {
    const next = [];
    for (const id of frontier) {
      for (const neighbor of neighbors.get(id) ?? []) {
        if (!found.has(neighbor)) {
          found.add(neighbor);
          next.push(neighbor);
        }
      }
    }
    frontier = next;
  }
  return {
    ids: found,
    edges: edges.filter(edge => {
      const from = fileFocus ? project(edge.from) : edge.from;
      const to = fileFocus ? project(edge.to) : edge.to;
      return found.has(from) && found.has(to);
    }),
  };
}

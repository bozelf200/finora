// Staged edits for the MCP tool switches: `draft` maps tool name -> wanted state, only where it differs from the saved one.
export const isToolOn = (draft, tool) => draft[tool.name] ?? tool.active;

export function stageTool(draft, tools, name, on) {
  const tool = tools.find(x => x.name === name);
  if (!tool || tool.always_on) return draft;
  const next = { ...draft };
  if (on === tool.active) delete next[name];
  else next[name] = on;
  return next;
}

export const changedTools = (draft, tools) =>
  tools.filter(x => !x.always_on && isToolOn(draft, x) !== x.active).map(x => x.name);

export const enabledToolsForSave = (draft, tools) =>
  tools.filter(x => !x.always_on && isToolOn(draft, x)).map(x => x.name);

// Centers the active tab inside its own strip. Unlike scrollIntoView this never moves the page.
export function centerTab(strip) {
  const tab = strip?.querySelector(".ws-tab.active");
  if (tab) strip.scrollLeft = tab.offsetLeft - strip.offsetLeft - (strip.clientWidth - tab.offsetWidth) / 2;
}

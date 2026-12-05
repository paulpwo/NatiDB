/* Lets the menu run the statement or script of the active SQL tab: each tab's editor registers its commands. */

export interface EditorCommands {
  runStatement(): void;
  runScript(): void;
}

const editors = new Map<string, EditorCommands>();

/** Registers a tab's commands; the returned function removes them. */
export function registerEditor(tabId: string, commands: EditorCommands): () => void {
  editors.set(tabId, commands);
  return () => {
    if (editors.get(tabId) === commands) editors.delete(tabId);
  };
}

export function editorFor(tabId: string | null): EditorCommands | undefined {
  return tabId ? editors.get(tabId) : undefined;
}

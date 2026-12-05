/*
 * Where and how an assistant block lands in a script: on its own lines, with one blank line before and after
 * unless the surrounding text already provides it.
 */

export interface BlockInsertion {
  /** Text to insert at the caret, including the separating newlines. */
  insert: string;
  /** Offset of the block's first character inside `insert`. */
  start: number;
}

export function blockInsertion(doc: string, pos: number, block: string): BlockInsertion {
  const text = block.replace(/\s+$/, "");
  const before = doc.slice(0, pos);
  const after = doc.slice(pos);

  let prefix = "";
  if (before.trim() !== "") {
    const trailing = /\n*$/.exec(before.replace(/[ \t]+$/, ""))![0].length;
    prefix = "\n".repeat(Math.max(0, 2 - trailing));
  }
  const rest = after.replace(/^[ \t]+/, "");
  const leading = /^\n*/.exec(rest)![0].length;
  const suffix = rest.trim() === "" ? "\n" : "\n".repeat(Math.max(0, 2 - leading));

  return { insert: prefix + text + suffix, start: prefix.length };
}

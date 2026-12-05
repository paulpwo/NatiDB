/* Keeps Tab focus inside a node, focuses its first control and restores focus on destroy. */

const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

export function focusables(node: HTMLElement): HTMLElement[] {
  return [...node.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => !el.hasAttribute("hidden"));
}

export function trapFocus(node: HTMLElement, opts: { initial?: string } = {}) {
  const previous = document.activeElement as HTMLElement | null;
  const first = (opts.initial && node.querySelector<HTMLElement>(opts.initial)) || focusables(node)[0] || node;
  first.focus();

  function onKey(e: KeyboardEvent) {
    if (e.key !== "Tab") return;
    const items = focusables(node);
    if (items.length === 0) {
      e.preventDefault();
      return;
    }
    const head = items[0];
    const tail = items[items.length - 1];
    const current = document.activeElement;
    if (e.shiftKey && (current === head || !node.contains(current))) {
      e.preventDefault();
      tail.focus();
    } else if (!e.shiftKey && (current === tail || !node.contains(current))) {
      e.preventDefault();
      head.focus();
    }
  }
  node.addEventListener("keydown", onKey);
  return {
    destroy() {
      node.removeEventListener("keydown", onKey);
      previous?.focus?.();
    },
  };
}

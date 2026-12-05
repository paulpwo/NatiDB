/* One context menu at a time, opened at the pointer by any component. */

export interface MenuItem {
  label?: string;
  icon?: import("./icon").IconComponent;
  onselect?: () => void;
  danger?: boolean;
  disabled?: boolean;
  separator?: boolean;
}

class ContextMenuState {
  items = $state.raw<MenuItem[]>([]);
  x = $state(0);
  y = $state(0);
  visible = $state(false);

  open(e: MouseEvent, items: MenuItem[]): void {
    e.preventDefault();
    this.items = items;
    this.x = e.clientX;
    this.y = e.clientY;
    this.visible = true;
  }

  close(): void {
    this.visible = false;
  }
}

export const contextMenu = new ContextMenuState();

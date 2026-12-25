export interface MenuPoint {
  x: number;
  y: number;
}

export interface MenuSize {
  width: number;
  height: number;
}

export interface MenuRect {
  left: number;
  right: number;
  top: number;
  bottom: number;
}

export interface SubmenuPositionInput {
  menuRect: MenuRect;
  openerRect: MenuRect;
  submenuSize: MenuSize;
  viewport: MenuSize;
  rtl?: boolean;
  margin?: number;
  overlap?: number;
  verticalOffset?: number;
}

function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(value, Math.max(min, max)));
}

export function clampMenuPosition(
  anchor: MenuPoint,
  menuSize: MenuSize,
  viewport: MenuSize,
  margin = 6,
): MenuPoint {
  return {
    x: clamp(anchor.x, margin, viewport.width - menuSize.width - margin),
    y: clamp(anchor.y, margin, viewport.height - menuSize.height - margin),
  };
}

export function computeSubmenuPosition({
  menuRect,
  openerRect,
  submenuSize,
  viewport,
  rtl = false,
  margin = 6,
  overlap = 3,
  verticalOffset = 4,
}: SubmenuPositionInput): MenuPoint {
  const rightX = menuRect.right - overlap;
  const leftX = menuRect.left - submenuSize.width + overlap;
  const maxX = Math.max(margin, viewport.width - submenuSize.width - margin);

  let rawX: number;
  if (rtl) {
    const fitsLeft = leftX >= margin;
    const fitsRight = rightX + submenuSize.width <= viewport.width - margin;
    rawX = fitsLeft || !fitsRight ? leftX : rightX;
  } else {
    const fitsRight = rightX + submenuSize.width <= viewport.width - margin;
    const fitsLeft = leftX >= margin;
    rawX = fitsRight || !fitsLeft ? rightX : leftX;
  }

  return {
    x: clamp(rawX, margin, maxX),
    y: clamp(openerRect.top - verticalOffset, margin, viewport.height - submenuSize.height - margin),
  };
}

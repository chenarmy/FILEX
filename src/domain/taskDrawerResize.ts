export type TaskDrawerResizeMode = 'height' | 'width' | 'both';

export interface TaskDrawerViewport {
  innerWidth: number;
  innerHeight: number;
}

export interface TaskDrawerDimensions {
  width: number;
  height: number;
}

export const MIN_TASK_DRAWER_WIDTH = 420;
export const MAX_TASK_DRAWER_WIDTH = 2_400;
export const MIN_TASK_DRAWER_HEIGHT = 160;
export const MAX_TASK_DRAWER_HEIGHT = 1_600;
export const TASK_DRAWER_HORIZONTAL_MARGIN = 24;
export const TASK_DRAWER_VERTICAL_MARGIN = 96;

export function maxTaskDrawerViewportWidth(viewport: TaskDrawerViewport): number {
  return Math.min(
    MAX_TASK_DRAWER_WIDTH,
    Math.max(MIN_TASK_DRAWER_WIDTH, Math.floor(viewport.innerWidth - TASK_DRAWER_HORIZONTAL_MARGIN)),
  );
}

export function maxTaskDrawerViewportHeight(viewport: TaskDrawerViewport): number {
  return Math.min(
    MAX_TASK_DRAWER_HEIGHT,
    Math.max(MIN_TASK_DRAWER_HEIGHT, Math.floor(viewport.innerHeight - TASK_DRAWER_VERTICAL_MARGIN)),
  );
}

export function clampTaskDrawerWidth(width: number, viewport: TaskDrawerViewport): number {
  return Math.min(maxTaskDrawerViewportWidth(viewport), Math.max(MIN_TASK_DRAWER_WIDTH, Math.round(width)));
}

export function clampTaskDrawerHeight(height: number, viewport: TaskDrawerViewport): number {
  return Math.min(maxTaskDrawerViewportHeight(viewport), Math.max(MIN_TASK_DRAWER_HEIGHT, Math.round(height)));
}

export function computePointerResizeDimensions(options: {
  mode: TaskDrawerResizeMode;
  initial: TaskDrawerDimensions;
  startX: number;
  startY: number;
  clientX: number;
  clientY: number;
  rtl: boolean;
  viewport: TaskDrawerViewport;
}): TaskDrawerDimensions {
  const { mode, initial, startX, startY, clientX, clientY, rtl, viewport } = options;
  let width = initial.width;
  let height = initial.height;

  if (mode === 'height' || mode === 'both') {
    height = clampTaskDrawerHeight(initial.height + startY - clientY, viewport);
  }
  if (mode === 'width' || mode === 'both') {
    const deltaX = rtl ? clientX - startX : startX - clientX;
    width = clampTaskDrawerWidth(initial.width + deltaX, viewport);
  }

  return { width, height };
}

export function computeKeyboardResizeDimensions(options: {
  mode: TaskDrawerResizeMode;
  current: TaskDrawerDimensions;
  key: string;
  rtl: boolean;
  viewport: TaskDrawerViewport;
}): TaskDrawerDimensions | null {
  const { mode, current, key, rtl, viewport } = options;
  const vertical = key === 'ArrowUp' || key === 'ArrowDown';
  const horizontal = key === 'ArrowLeft' || key === 'ArrowRight';
  const allowsVertical = mode === 'height' || mode === 'both';
  const allowsHorizontal = mode === 'width' || mode === 'both';

  if ((vertical && !allowsVertical) || (horizontal && !allowsHorizontal) || (!vertical && !horizontal)) {
    return null;
  }

  let width = current.width;
  let height = current.height;

  if (vertical) {
    height = clampTaskDrawerHeight(current.height + (key === 'ArrowUp' ? 16 : -16), viewport);
  }
  if (horizontal) {
    const grow = rtl ? key === 'ArrowRight' : key === 'ArrowLeft';
    width = clampTaskDrawerWidth(current.width + (grow ? 24 : -24), viewport);
  }

  return { width, height };
}

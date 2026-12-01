import { describe, expect, it } from 'vitest';
import {
  clampTaskDrawerHeight,
  clampTaskDrawerWidth,
  computeKeyboardResizeDimensions,
  computePointerResizeDimensions,
  MIN_TASK_DRAWER_HEIGHT,
  MIN_TASK_DRAWER_WIDTH,
} from '@/domain/taskDrawerResize';

describe('task drawer resize calculations', () => {
  const viewport = { innerWidth: 1440, innerHeight: 900 };

  it('resizes height, width, and both axes via pointer drag in LTR', () => {
    const initial = { width: 720, height: 260 };

    expect(computePointerResizeDimensions({
      mode: 'height',
      initial,
      startX: 900,
      startY: 600,
      clientX: 700,
      clientY: 420,
      rtl: false,
      viewport,
    })).toEqual({ width: 720, height: 440 });

    expect(computePointerResizeDimensions({
      mode: 'width',
      initial,
      startX: 700,
      startY: 500,
      clientX: 520,
      clientY: 300,
      rtl: false,
      viewport,
    })).toEqual({ width: 900, height: 260 });

    expect(computePointerResizeDimensions({
      mode: 'both',
      initial,
      startX: 700,
      startY: 600,
      clientX: 500,
      clientY: 360,
      rtl: false,
      viewport,
    })).toEqual({ width: 920, height: 500 });
  });

  it('reverses horizontal drag delta in RTL and clamps to viewport and minimum bounds', () => {
    const initial = { width: 720, height: 260 };

    expect(computePointerResizeDimensions({
      mode: 'width',
      initial,
      startX: 720,
      startY: 500,
      clientX: 860,
      clientY: 500,
      rtl: true,
      viewport,
    })).toEqual({ width: 860, height: 260 });

    expect(computePointerResizeDimensions({
      mode: 'both',
      initial,
      startX: 720,
      startY: 500,
      clientX: 3000,
      clientY: -500,
      rtl: true,
      viewport,
    })).toEqual({ width: 1416, height: 804 });

    expect(computePointerResizeDimensions({
      mode: 'both',
      initial,
      startX: 720,
      startY: 500,
      clientX: -500,
      clientY: 1200,
      rtl: true,
      viewport,
    })).toEqual({ width: MIN_TASK_DRAWER_WIDTH, height: MIN_TASK_DRAWER_HEIGHT });
  });

  it('supports keyboard arrow steps for edge and corner resizers in LTR and RTL', () => {
    const current = { width: 720, height: 260 };

    expect(computeKeyboardResizeDimensions({
      mode: 'height',
      current,
      key: 'ArrowUp',
      rtl: false,
      viewport,
    })).toEqual({ width: 720, height: 276 });

    expect(computeKeyboardResizeDimensions({
      mode: 'height',
      current,
      key: 'ArrowLeft',
      rtl: false,
      viewport,
    })).toBeNull();

    expect(computeKeyboardResizeDimensions({
      mode: 'width',
      current,
      key: 'ArrowLeft',
      rtl: false,
      viewport,
    })).toEqual({ width: 744, height: 260 });

    expect(computeKeyboardResizeDimensions({
      mode: 'width',
      current,
      key: 'ArrowRight',
      rtl: true,
      viewport,
    })).toEqual({ width: 744, height: 260 });

    expect(computeKeyboardResizeDimensions({
      mode: 'both',
      current,
      key: 'ArrowDown',
      rtl: false,
      viewport,
    })).toEqual({ width: 720, height: 244 });
  });

  it('clamps width and height safely on compact windows', () => {
    const compact = { innerWidth: 640, innerHeight: 400 };
    expect(clampTaskDrawerWidth(1200, compact)).toBe(616);
    expect(clampTaskDrawerHeight(900, compact)).toBe(304);
    expect(clampTaskDrawerWidth(200, compact)).toBe(MIN_TASK_DRAWER_WIDTH);
    expect(clampTaskDrawerHeight(50, compact)).toBe(MIN_TASK_DRAWER_HEIGHT);
  });
});

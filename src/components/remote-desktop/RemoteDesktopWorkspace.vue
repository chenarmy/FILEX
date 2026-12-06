<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { ClipboardCopy, Keyboard, Maximize2, Monitor, Power, ShieldCheck } from 'lucide-vue-next';
import { t } from '@/i18n';
import { useRemoteDesktopStore } from '@/stores/remoteDesktop';
import { useSessionsStore } from '@/stores/sessions';
import type { RemoteDesktopFrameEvent, RemoteDesktopScaleMode, RemoteDesktopSpecialCombo, SessionSummary } from '@/types/contracts';

const props = defineProps<{
  session: SessionSummary;
}>();

const remoteDesktop = useRemoteDesktopStore();
const sessions = useSessionsStore();
const canvasRef = ref<HTMLCanvasElement | null>(null);
const keyboardCaptured = ref(false);
const clipboardText = ref('');
const showClipboardBox = ref(false);

const scaleMode = computed<RemoteDesktopScaleMode>(() =>
  remoteDesktop.scaleModeBySession[props.session.id] ?? 'fit',
);
const desktopSize = computed(() =>
  remoteDesktop.desktopSizeBySession[props.session.id] ?? { width: 1280, height: 800 },
);
const desktopTitle = computed(() =>
  remoteDesktop.desktopTitleBySession[props.session.id] ?? `${props.session.host}:${props.session.port}`,
);
const closedReason = computed(() => remoteDesktop.closedReasonBySession[props.session.id] ?? null);
const clipboardEnabled = computed(() => props.session.capabilities.includes('remote_clipboard'));

let unsubscribeFrame: (() => void) | null = null;
let pointerButtons = 0;

function drawFrame(frame: RemoteDesktopFrameEvent): void {
  const canvas = canvasRef.value;
  if (!canvas) return;
  if (canvas.width !== frame.desktopWidth || canvas.height !== frame.desktopHeight) {
    canvas.width = frame.desktopWidth;
    canvas.height = frame.desktopHeight;
  }
  const ctx = canvas.getContext('2d');
  if (!ctx) return;
  const img = new Image();
  img.onload = () => {
    ctx.drawImage(img, frame.x, frame.y, frame.width, frame.height);
  };
  img.src = `data:image/png;base64,${frame.dataBase64}`;
}

function attachFrameListener(sessionId: string): void {
  unsubscribeFrame?.();
  unsubscribeFrame = remoteDesktop.onFrame(sessionId, drawFrame);
}

onMounted(() => {
  void remoteDesktop.ensureEventSubscription();
  attachFrameListener(props.session.id);
});

watch(() => props.session.id, (nextId) => {
  attachFrameListener(nextId);
});

onBeforeUnmount(() => {
  unsubscribeFrame?.();
  unsubscribeFrame = null;
});

function canvasCoords(event: MouseEvent): { x: number; y: number } {
  const canvas = canvasRef.value;
  if (!canvas) return { x: 0, y: 0 };
  const rect = canvas.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return { x: 0, y: 0 };
  const x = Math.max(0, Math.min(canvas.width - 1, Math.round(((event.clientX - rect.left) / rect.width) * canvas.width)));
  const y = Math.max(0, Math.min(canvas.height - 1, Math.round(((event.clientY - rect.top) / rect.height) * canvas.height)));
  return { x, y };
}

function mapButtons(buttons: number): number {
  let mask = 0;
  if (buttons & 1) mask |= 1; // left
  if (buttons & 4) mask |= 2; // middle
  if (buttons & 2) mask |= 4; // right
  return mask;
}

function handlePointer(event: MouseEvent): void {
  if (closedReason.value) return;
  pointerButtons = mapButtons(event.buttons);
  const { x, y } = canvasCoords(event);
  void remoteDesktop.sendInput(props.session.id, { kind: 'pointer', x, y, buttonMask: pointerButtons });
}

function handleWheel(event: WheelEvent): void {
  if (closedReason.value) return;
  event.preventDefault();
  const { x, y } = canvasCoords(event);
  void remoteDesktop.sendInput(props.session.id, {
    kind: 'wheel',
    x,
    y,
    deltaX: Math.trunc(event.deltaX),
    deltaY: Math.trunc(event.deltaY),
  });
}

function keyEventToKeysym(event: KeyboardEvent): number {
  const special: Record<string, number> = {
    Backspace: 0xFF08,
    Tab: 0xFF09,
    Enter: 0xFF0D,
    Escape: 0xFF1B,
    Insert: 0xFF63,
    Delete: 0xFFFF,
    Home: 0xFF50,
    End: 0xFF57,
    PageUp: 0xFF55,
    PageDown: 0xFF56,
    ArrowLeft: 0xFF51,
    ArrowUp: 0xFF52,
    ArrowRight: 0xFF53,
    ArrowDown: 0xFF54,
    Shift: 0xFFE1,
    Control: 0xFFE3,
    Alt: 0xFFE9,
    Meta: 0xFFEB,
  };
  if (event.key in special) return special[event.key]!;
  if (event.key.startsWith('F') && event.key.length <= 3) {
    const num = Number(event.key.slice(1));
    if (num >= 1 && num <= 12) return 0xFFBD + num;
  }
  if (event.key.length === 1) {
    const codePoint = event.key.codePointAt(0) ?? 0;
    return codePoint <= 0xFF ? codePoint : 0x01000000 | codePoint;
  }
  return 0;
}

function keyEventToScancode(code: string): { scancode: number; extended: boolean } {
  const map: Record<string, [number, boolean]> = {
    Escape: [0x01, false],
    Digit1: [0x02, false], Digit2: [0x03, false], Digit3: [0x04, false], Digit4: [0x05, false],
    Digit5: [0x06, false], Digit6: [0x07, false], Digit7: [0x08, false], Digit8: [0x09, false],
    Digit9: [0x0A, false], Digit0: [0x0B, false], Minus: [0x0C, false], Equal: [0x0D, false],
    Backspace: [0x0E, false], Tab: [0x0F, false],
    KeyQ: [0x10, false], KeyW: [0x11, false], KeyE: [0x12, false], KeyR: [0x13, false],
    KeyT: [0x14, false], KeyY: [0x15, false], KeyU: [0x16, false], KeyI: [0x17, false],
    KeyO: [0x18, false], KeyP: [0x19, false], BracketLeft: [0x1A, false], BracketRight: [0x1B, false],
    Enter: [0x1C, false], ControlLeft: [0x1D, false],
    KeyA: [0x1E, false], KeyS: [0x1F, false], KeyD: [0x20, false], KeyF: [0x21, false],
    KeyG: [0x22, false], KeyH: [0x23, false], KeyJ: [0x24, false], KeyK: [0x25, false],
    KeyL: [0x26, false], Semicolon: [0x27, false], Quote: [0x28, false], Backquote: [0x29, false],
    ShiftLeft: [0x2A, false], Backslash: [0x2B, false],
    KeyZ: [0x2C, false], KeyX: [0x2D, false], KeyC: [0x2E, false], KeyV: [0x2F, false],
    KeyB: [0x30, false], KeyN: [0x31, false], KeyM: [0x32, false], Comma: [0x33, false],
    Period: [0x34, false], Slash: [0x35, false], ShiftRight: [0x36, false], AltLeft: [0x38, false],
    Space: [0x39, false],
    ArrowUp: [0x48, true], ArrowLeft: [0x4B, true], ArrowRight: [0x4D, true], ArrowDown: [0x50, true],
    Delete: [0x53, true], Home: [0x47, true], End: [0x4F, true], PageUp: [0x49, true], PageDown: [0x51, true],
  };
  const found = map[code];
  return found ? { scancode: found[0], extended: found[1] } : { scancode: 0, extended: false };
}

function handleKey(event: KeyboardEvent, pressed: boolean): void {
  if (!keyboardCaptured.value || closedReason.value) return;
  if (pressed && event.ctrlKey && event.altKey && event.key === 'Escape') {
    keyboardCaptured.value = false;
    canvasRef.value?.blur();
    return;
  }
  event.preventDefault();
  const keysym = keyEventToKeysym(event);
  const { scancode, extended } = keyEventToScancode(event.code);
  if (keysym === 0 && scancode === 0) return;
  void remoteDesktop.sendInput(props.session.id, { kind: 'key', keysym, scancode, extended, pressed });
}

function sendCombo(combo: RemoteDesktopSpecialCombo): void {
  void remoteDesktop.sendInput(props.session.id, { kind: 'specialCombo', combo });
}

function pushClipboard(): void {
  if (!clipboardText.value) return;
  void remoteDesktop.sendInput(props.session.id, { kind: 'clipboard', text: clipboardText.value });
  showClipboardBox.value = false;
}

async function disconnect(): Promise<void> {
  await remoteDesktop.disconnect(props.session.id);
  sessions.removeLocalOnlySession(props.session.id);
}
</script>

<template>
  <section class="rd-workspace" :aria-label="t('remoteDesktop.workspaceTitle')">
    <header class="rd-toolbar">
      <div class="rd-toolbar-group">
        <Monitor :size="14" />
        <span class="rd-protocol-badge">{{ session.sessionKind.toUpperCase() }}</span>
        <strong class="rd-title">{{ desktopTitle }}</strong>
        <span class="rd-meta">{{ desktopSize.width }}×{{ desktopSize.height }}</span>
        <span class="rd-trust-pill"><ShieldCheck :size="12" />{{ t('remoteDesktop.verifiedHost') }}</span>
      </div>
      <div class="rd-toolbar-group">
        <span v-if="keyboardCaptured" class="rd-capture-pill">
          <Keyboard :size="12" />{{ t('remoteDesktop.keyboardCaptured') }}
        </span>
        <select
          class="rd-scale-select"
          :value="scaleMode"
          :aria-label="t('remoteDesktop.scaleMode')"
          @change="remoteDesktop.setScaleMode(session.id, ($event.target as HTMLSelectElement).value as RemoteDesktopScaleMode)"
        >
          <option value="fit">{{ t('remoteDesktop.scaleFit') }}</option>
          <option value="actual">{{ t('remoteDesktop.scaleActual') }}</option>
          <option value="stretch">{{ t('remoteDesktop.scaleStretch') }}</option>
        </select>
        <button type="button" class="button compact" @click="sendCombo('ctrl_alt_del')">Ctrl+Alt+Del</button>
        <button v-if="clipboardEnabled" type="button" class="button compact" @click="showClipboardBox = !showClipboardBox">
          <ClipboardCopy :size="12" />{{ t('remoteDesktop.clipboard') }}
        </button>
        <button type="button" class="button compact" @click="remoteDesktop.sendInput(session.id, { kind: 'resize', width: desktopSize.width, height: desktopSize.height })">
          <Maximize2 :size="12" />{{ t('remoteDesktop.refresh') }}
        </button>
        <button type="button" class="button compact danger" @click="disconnect">
          <Power :size="12" />{{ t('remoteDesktop.disconnect') }}
        </button>
      </div>
    </header>

    <div v-if="showClipboardBox" class="rd-clipboard-bar">
      <input v-model="clipboardText" :placeholder="t('remoteDesktop.clipboardPlaceholder')" @keydown.enter="pushClipboard">
      <button type="button" class="button primary compact" @click="pushClipboard">{{ t('remoteDesktop.sendClipboard') }}</button>
    </div>

    <div class="rd-viewport" :class="`scale-${scaleMode}`">
      <div v-if="closedReason" class="rd-closed-banner" role="alert">
        {{ t('remoteDesktop.disconnectedBanner', { reason: closedReason }) }}
      </div>
      <canvas
        ref="canvasRef"
        class="rd-canvas"
        tabindex="0"
        :width="desktopSize.width"
        :height="desktopSize.height"
        @focus="keyboardCaptured = true"
        @blur="keyboardCaptured = false"
        @mousedown="(e) => { canvasRef?.focus(); handlePointer(e); }"
        @mouseup="handlePointer"
        @mousemove="handlePointer"
        @wheel="handleWheel"
        @contextmenu.prevent
        @keydown="handleKey($event, true)"
        @keyup="handleKey($event, false)"
      />
    </div>
  </section>
</template>

<style scoped>
.rd-workspace {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  background: hsl(var(--background));
}
.rd-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 6px 12px;
  border-bottom: 1px solid hsl(var(--border));
  background: hsl(var(--card));
  flex-wrap: wrap;
}
.rd-toolbar-group {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
.rd-protocol-badge {
  font-size: 10px;
  font-weight: 700;
  padding: 1px 6px;
  border-radius: 3px;
  background: hsl(var(--primary) / 0.18);
  color: hsl(var(--primary));
}
.rd-title {
  font-size: 12px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.rd-meta {
  font-size: 11px;
  color: hsl(var(--muted-foreground));
  font-family: var(--font-mono);
}
.rd-trust-pill,
.rd-capture-pill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 11px;
  padding: 1px 6px;
  border-radius: 3px;
  background: hsl(var(--muted));
  color: hsl(var(--muted-foreground));
}
.rd-capture-pill {
  color: hsl(var(--primary));
}
.rd-scale-select {
  height: 24px;
  font-size: 11px;
  padding: 0 6px;
  color: hsl(var(--foreground));
  background: hsl(var(--surface-inset));
  border: 1px solid hsl(var(--input));
  border-radius: var(--radius);
}
.rd-clipboard-bar {
  display: flex;
  gap: 6px;
  padding: 6px 12px;
  border-bottom: 1px solid hsl(var(--border));
  background: hsl(var(--muted));
}
.rd-clipboard-bar input {
  flex: 1;
}
.rd-viewport {
  position: relative;
  flex: 1;
  min-height: 0;
  overflow: auto;
  display: flex;
  align-items: center;
  justify-content: center;
  background: hsl(var(--terminal-bg));
}
.rd-canvas {
  display: block;
  outline: none;
  background: #0f131b;
}
.rd-canvas:focus {
  box-shadow: inset 0 0 0 1px hsl(var(--primary));
}
.rd-viewport.scale-fit .rd-canvas {
  max-width: 100%;
  max-height: 100%;
  width: auto;
  height: auto;
  object-fit: contain;
}
.rd-viewport.scale-stretch .rd-canvas {
  width: 100%;
  height: 100%;
}
.rd-closed-banner {
  position: absolute;
  top: 10px;
  left: 50%;
  transform: translateX(-50%);
  padding: 6px 12px;
  border-radius: 4px;
  background: hsl(var(--destructive));
  color: hsl(var(--destructive-foreground));
  font-size: 12px;
  z-index: 2;
}
</style>

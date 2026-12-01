<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref } from 'vue';
import { LocateFixed } from 'lucide-vue-next';
import DirectoryTreeNode from '@/components/files/DirectoryTreeNode.vue';
import { directoryName, type DirectoryTreeEntry } from '@/domain/directoryNavigation';
import { t } from '@/i18n';

const props = defineProps<{
  rootPath: string;
  activePath: string;
  label: string;
  childrenByPath: Record<string, DirectoryTreeEntry[]>;
  expandedPaths: string[];
  loadingPaths: string[];
  errorPaths: string[];
  pane?: 'local' | 'remote' | undefined;
  dropTargetPath?: string | null | undefined;
}>();

const emit = defineEmits<{
  navigate: [path: string];
  toggle: [path: string];
  locate: [];
}>();

const treeNavRef = ref<HTMLElement | null>(null);
const locatedPath = ref<string | null>(null);
let locateHighlightTimer: number | null = null;

const canLocate = computed(() => Boolean(props.activePath && props.activePath !== '.'));

const root = computed<DirectoryTreeEntry>(() => ({
  name: directoryName(props.rootPath),
  path: props.rootPath,
}));

async function scrollToActive(): Promise<void> {
  await nextTick();
  const container = treeNavRef.value;
  if (!container) return;
  const activeRow = container.querySelector<HTMLElement>('.directory-tree-row.active');
  if (!activeRow) return;
  const reduceMotion = document.documentElement.dataset.reduceMotion === 'true';
  activeRow.scrollIntoView({
    block: 'center',
    inline: 'nearest',
    behavior: reduceMotion ? 'auto' : 'smooth',
  });
  locatedPath.value = props.activePath;
  if (locateHighlightTimer !== null) window.clearTimeout(locateHighlightTimer);
  locateHighlightTimer = window.setTimeout(() => {
    locatedPath.value = null;
    locateHighlightTimer = null;
  }, 1_100);
}

onBeforeUnmount(() => {
  if (locateHighlightTimer !== null) {
    window.clearTimeout(locateHighlightTimer);
    locateHighlightTimer = null;
  }
});

defineExpose({ scrollToActive });
</script>

<template>
  <nav ref="treeNavRef" class="directory-tree" :aria-label="label">
    <div class="directory-tree-heading">
      <span>{{ label }}</span>
      <button
        type="button"
        class="directory-tree-locate"
        :disabled="!canLocate"
        :aria-label="t('files.locateCurrentDirectory')"
        :title="t('files.locateCurrentDirectory')"
        @click="emit('locate')"
      >
        <LocateFixed :size="12" />
      </button>
    </div>
    <ul role="tree">
      <DirectoryTreeNode
        :node="root"
        :level="1"
        :active-path="activePath"
        :located-path="locatedPath"
        :children-by-path="childrenByPath"
        :expanded-paths="expandedPaths"
        :loading-paths="loadingPaths"
        :error-paths="errorPaths"
        :pane="pane"
        :drop-target-path="dropTargetPath"
        @navigate="emit('navigate', $event)"
        @toggle="emit('toggle', $event)"
      />
    </ul>
  </nav>
</template>

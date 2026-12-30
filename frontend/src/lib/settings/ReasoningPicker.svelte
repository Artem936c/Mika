<script lang="ts">
  import { untrack } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { isMessageKey, t } from '../i18n';

  type Support = {
    levels: string[];
    api: 'responses' | 'router' | 'chat' | 'anthropic' | 'ollama' | null;
    supported: boolean | null;
    default: string | null;
    source: string;
  };

  let { kind, baseUrl, model, apiKey, picked, value, onchange, busy = $bindable(false) }: {
    kind: string;
    baseUrl: string;
    model: string;
    apiKey: string;
    picked: number;
    value: string;
    onchange: (value: string) => void;
    busy: boolean;
  } = $props();

  let support = $state<Support | null>(null);
  let error = $state('');
  let request = 0;
  let lastPick = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const options = $derived(support?.levels ?? []);
  const luna = $derived(/^gpt-6-(luna|sol)(-\d{4}-\d{2}-\d{2})?$/.test(model.trim()));

  function levelName(level: string) {
    const key = 'reasoning.' + level;
    return isMessageKey(key) ? t(key) : level;
  }

  async function load(refresh: boolean) {
    // An explicit check takes priority over a pending local cache lookup.
    clearTimeout(timer);
    const id = ++request;
    busy = true;
    error = '';
    try {
      const result = await invoke<Support>('model_reasoning', {
        kind, baseUrl, model, refresh, apiKey: refresh && apiKey.trim() ? apiKey : null,
      });
      if (id !== request || !result) return;
      support = result;
      if (value && result.supported !== null && !result.levels.includes(value)) {
        onchange('');
        error = t('reasoning.reset');
      }
    } catch (e) {
      if (id === request) error = t('reasoning.refreshError') + ' ' + String(e);
    } finally {
      if (id === request) busy = false;
    }
  }

  $effect(() => {
    const revision = picked;
    // Typing never initiates a network request. A selection in the model
    // list uses its cached metadata; Ollama advertises controls separately.
    if (!model.trim() || !kind) return;
    // Track edits even when the chosen model name stays the same.
    void baseUrl;
    const show = kind === 'ollama' && lastPick !== revision;
    lastPick = revision;
    support = null;
    error = '';
    timer = setTimeout(() => untrack(() => void load(show)), 120);
    return () => {
      clearTimeout(timer);
      request++;
      busy = false;
    };
  });
</script>

<div class="reasoning" data-reasoning>
  <div class="controls">
    {#if options.length || value}
      <label>
        <span class="lbl">{t('reasoning.label')}</span>
        <select class="fld" data-effort value={value} disabled={busy}
          onchange={(event) => onchange(event.currentTarget.value)}>
          <option value="">{t('reasoning.auto')}</option>
          {#each options.length ? options : [value] as level (level)}
            <option value={level}>{levelName(level)}</option>
          {/each}
        </select>
      </label>
    {:else}
      <span class="lbl">{t('reasoning.label')}</span>
    {/if}
    <button type="button" class="bt" data-check-reasoning disabled={busy || !model.trim()}
      title={t('reasoning.tip')} onclick={() => load(true)}>
      {busy ? t('reasoning.checking') : t('reasoning.refresh')}
    </button>
  </div>
  <div class="description" aria-live="polite">
    {#if support?.api === 'responses'}
      {#if support.source === 'documentation'}{t('reasoning.openai')} {/if}
      {value ? t('reasoning.responses') : luna ? t('reasoning.luna') : t('reasoning.automatic')}
    {:else if support?.source === 'parameter'}
      {t('reasoning.parameter')}
    {:else if support?.source === 'saved'}
      {t('reasoning.saved')}
    {:else if options.length}
      {t('reasoning.catalog')}
      {#if support?.default}{t('reasoning.default', { level: levelName(support.default) })}{/if}
    {:else if support?.supported === true}
      {t('reasoning.fixed')}
    {:else if support?.supported === false}
      {t('reasoning.unsupported')}
    {:else if !busy}
      {t('reasoning.unknown')}
    {/if}
    {#if error}<span class="error" role="alert">{error}</span>{/if}
  </div>
</div>

<style>
  .reasoning { margin-top: 14px; min-width: 0; }
  .controls { display: flex; flex-wrap: wrap; align-items: end; gap: 8px; }
  .controls label, .controls > span { flex: 1 1 150px; min-width: 0; }
  .lbl { display: block; margin: 0 0 6px; }
  .controls > span { align-self: center; margin-bottom: 0; }
  select { min-height: 36px; cursor: pointer; color-scheme: dark; }
  option { background: var(--panel); color: var(--text); }
  .description { font-size: 12px; line-height: 1.45; color: var(--mute); margin-top: 6px; overflow-wrap: anywhere; }
  .error { color: var(--bad); display: block; user-select: text; }
  .bt { min-height: 36px; }
</style>

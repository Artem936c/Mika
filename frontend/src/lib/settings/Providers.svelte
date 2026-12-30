<script lang="ts">
  import ModelPicker from './ModelPicker.svelte';
  import ReasoningPicker from './ReasoningPicker.svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { onDestroy, onMount, tick } from 'svelte';
  import Icon from '../Icon.svelte';
  import MediaProviders from './MediaProviders.svelte';
  import { formatSeconds } from '../chat';
  import { t } from '../i18n';
  import { address, localService, providers, type ProviderKind, type ProviderSettings } from '../providerSetup';

  let { onboarding = false, dirty = $bindable(false), busy = $bindable(false) }: {
    onboarding?: boolean;
    dirty?: boolean;
    busy?: boolean;
  } = $props();

  const kinds = Object.keys(providers) as ProviderKind[];
  let saved = $state<ProviderSettings>();
  let loadError = $state(false);
  let kind = $state<ProviderKind>('openai');
  let baseUrl = $state('');
  let model = $state('');
  let key = $state('');
  let status = $state('');
  let statusKind = $state<'ok' | 'bad' | ''>('');
  let feedback: HTMLDivElement;
  let saving = $state(false);
  let checking = $state(false);
  let effortOwner = $state('');
  let effort = $state('');
  let checkingReasoning = $state(false);
  let picked = $state(0);
  let latency = $state<number | null>(null);
  let revision = 0;
  let mediaOpen = $state(false);
  let mediaDirty = $state(false);
  let mediaBusy = $state(false);
  let mediaForm = $state<{ save: () => Promise<boolean> }>();
  let knownService = $state('');

  const endpoint = $derived(address(kind, baseUrl));
  const sameService = $derived(saved?.kind === kind && address(kind, saved.base_url) === endpoint);
  const service = $derived(JSON.stringify([kind, endpoint]));
  const hasKey = $derived(sameService ? !!saved?.has_key : knownService === service);
  const local = $derived(localService(kind, baseUrl));
  const needKey = $derived(!hasKey && !key.trim() && kind !== 'ollama' && !local);
  const identity = $derived(JSON.stringify([kind, endpoint, model.trim()]));
  const selectedEffort = $derived(effortOwner === identity ? effort : '');
  const changed = $derived(!!saved && (!sameService || saved.model !== model.trim() ||
    (saved.reasoning_effort ?? '') !== selectedEffort || !!key.trim()));
  const pending = $derived(saving || checking || checkingReasoning || mediaBusy);

  $effect(() => {
    dirty = changed || mediaDirty;
    busy = pending;
    return () => {
      dirty = false;
      busy = false;
    };
  });

  // The saved cloud key can be available again after using a local server.
  // An obsolete lookup must never affect another service or enable deletion.
  $effect(() => {
    knownService = '';
    if (!saved || sameService) return;
    const target = service;
    const args = { kind, baseUrl };
    let valid = true;
    const timer = setTimeout(async () => {
      const available = await invoke<boolean>('provider_has_key', args).catch(() => false);
      if (valid && available) knownService = target;
    }, 180);
    return () => {
      valid = false;
      clearTimeout(timer);
    };
  });

  function setEffort(next: string) {
    effortOwner = identity;
    effort = next;
  }

  function choose(next: ProviderKind) {
    if (next === kind) return;
    key = '';
    kind = next;
    const existing = saved?.kind === next ? saved : null;
    baseUrl = existing?.base_url ?? '';
    model = existing?.model ?? '';
    setEffort(existing?.reasoning_effort ?? '');
  }

  function changeAddress(next: string) {
    if (address(kind, next) !== endpoint) key = '';
    baseUrl = next;
  }

  $effect(() => {
    void identity;
    void selectedEffort;
    void key;
    revision++;
    checking = false;
    latency = null;
    status = '';
  });
  onDestroy(() => { revision++; });

  async function load() {
    loadError = false;
    try {
      const s = await invoke<ProviderSettings>('get_llm_settings');
      saved = s;
      kind = s.kind;
      baseUrl = s.base_url;
      model = s.model;
      setEffort(s.reasoning_effort ?? '');
    } catch {
      loadError = true;
    }
  }
  onMount(() => { void load(); });

  function draft() {
    return { kind, baseUrl: baseUrl.trim(), model: model.trim(), apiKey: key.trim() || null,
      reasoningEffort: selectedEffort || null };
  }

  async function show(message: string, type: typeof statusKind) {
    statusKind = type;
    status = message;
    await tick();
    if (!feedback?.isConnected) return;
    const rect = feedback.getBoundingClientRect();
    const view = feedback.closest('.page')?.getBoundingClientRect();
    if (view && (rect.top < view.top + 48 || rect.bottom > view.bottom - 12)) {
      feedback.scrollIntoView({block:'center', behavior:'instant'});
    }
  }

  // The welcome screen commits only edited sections. On retry, a section
  // that was already saved is left alone.
  export async function save(): Promise<boolean> {
    if (pending || (changed && !(await saveChat()))) return false;
    if (!mediaDirty) return true;
    mediaOpen = true;
    await tick();
    return !!(await mediaForm?.save());
  }

  async function saveChat(): Promise<boolean> {
    if (!saved || pending) return false;
    saving = true;
    const request = draft();
    try {
      const hasSavedKey = await invoke<boolean>('save_llm_settings', request);
      saved = {kind, base_url: request.baseUrl, model: request.model, has_key: hasSavedKey,
        reasoning_effort: request.reasoningEffort};
      key = '';
      await tick();
      await show(t('providers.saved'), 'ok');
      return true;
    } catch (e) {
      await show(String(e), 'bad');
      return false;
    } finally {
      saving = false;
    }
  }

  async function forgetKey() {
    if (!saved || !sameService || !hasKey || pending) return;
    saving = true;
    try {
      await invoke('forget_llm_key', { kind: saved.kind, baseUrl: saved.base_url });
      saved.has_key = false;
      latency = null;
      await show(t('providers.forgot'), 'ok');
    } catch (e) {
      await show(String(e), 'bad');
    } finally {
      saving = false;
    }
  }

  async function check() {
    if (pending || !saved) return;
    const attempt = ++revision;
    checking = true;
    latency = null;
    status = t('providers.checking');
    statusKind = '';
    try {
      const result = await invoke<number>('test_provider', draft());
      if (attempt !== revision) return;
      latency = result;
      await show(t(changed ? 'providers.test_only' : 'providers.checked', {value: formatSeconds(result)}), 'ok');
    } catch (e) {
      if (attempt === revision) await show(String(e), 'bad');
    } finally {
      if (attempt === revision) checking = false;
    }
  }
</script>

<div class="prov">
  <div class="ico"><Icon name="star" size={19} /></div>
  <div class="what">
    <b>{t('providers.llm')}</b>
    <small>{t(`providers.kind.${kind}`)}{model ? ` · ${model}` : ''}</small>
  </div>
  {#if latency !== null}
    <span class="lat ok">{t('providers.latency', { value: formatSeconds(latency) })}</span>
  {:else if needKey}
    <span class="lat warn">{t('providers.need_key')}</span>
  {:else if local && !hasKey && !key.trim()}
    <span class="lat">{t('providers.local')}</span>
  {:else}
    <span class="lat">{t('providers.unchecked')}</span>
  {/if}
</div>

{#if loadError}
  <p class="status bad" role="alert">{t('providers.load_failed')}</p>
  <button class="bt" onclick={load}>{t('providers.retry')}</button>
{/if}
<fieldset class="form" disabled={saving || !saved} aria-label={t('providers.llm')}>
  <div class="seg" role="radiogroup" aria-label={t('providers.kind_label')}>
    {#each kinds as k (k)}
      <button role="radio" aria-checked={kind === k} class:on={kind === k} onclick={() => choose(k)}>
        {t(`providers.kind.${k}`)}
      </button>
    {/each}
  </div>
  <label>
    <span class="lbl">{t('providers.url')}</span>
    <input class="fld" value={baseUrl} oninput={(e) => changeAddress(e.currentTarget.value)} placeholder={providers[kind]} spellcheck="false" />
  </label>
  {#if saved?.has_key && !sameService && !hasKey}
    <p class="hint" role="status">{t('providers.key_changed')}</p>
  {/if}
  <div class="lab">
    <span class="lbl">{t('providers.model')}</span>
    <ModelPicker bind:value={model} purpose="chat" {baseUrl} {kind} apiKey={key}
      placeholder={local ? t('providers.local_model') : kind === 'anthropic' ? 'claude-…' : 'gpt-4o-mini'} onpick={() => picked++} />
  </div>
  {#if model.trim()}
    <ReasoningPicker {kind} {model} {baseUrl} {picked} apiKey={key} value={selectedEffort}
      onchange={setEffort} bind:busy={checkingReasoning} />
  {/if}
  <label>
    <span class="lbl">{t('providers.key')}</span>
    <input
      class="fld"
      type="password"
      bind:value={key}
      placeholder={hasKey ? t('providers.key_saved') : local || kind === 'ollama' ? t('providers.key_optional') : 'sk-…'}
      autocomplete="off"
    />
  </label>
  <p class="hint">{t('providers.key_hint')}</p>
  {#if needKey}<p class="hint">{t('providers.list_hint')}</p>{/if}
  <div class="row">
    <button class="bt pri" onclick={saveChat} disabled={pending}>{t('providers.save')}</button>
    <button class="bt" onclick={check} disabled={pending} title={t('providers.check_tip')}>{t('providers.check')}</button>
    {#if sameService && hasKey && !key.trim()}<button class="bt no" onclick={forgetKey} disabled={pending}>{t('providers.forget')}</button>{/if}
  </div>
  <div bind:this={feedback} aria-live="polite">
    {#if status}<p class="status {statusKind}">{status}</p>{/if}
  </div>
</fieldset>

{#if onboarding}
  <button type="button" class="more" aria-expanded={mediaOpen} onclick={() => mediaOpen = !mediaOpen}>
    <span aria-hidden="true">{mediaOpen ? '−' : '+'}</span>{t('providers.more')}
  </button>
{/if}
<div hidden={onboarding && !mediaOpen}>
  <MediaProviders bind:this={mediaForm} bind:dirty={mediaDirty} bind:busy={mediaBusy} locked={saving} />
  <p class="hint">{t('providers.speech_hint')}</p>
</div>

<style>
  .more {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 6px 2px;
    background: none;
    border: none;
    font: inherit;
    font-size: 13px;
    color: var(--mute);
    text-align: left;
    cursor: pointer;
  }
  .more:hover { color: var(--ink); }
  .more span { font-size: 18px; }
  .more[aria-expanded="true"] { margin-bottom: 12px; }
  .prov {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 14px 16px;
    border-radius: 16px;
    border: 1px solid var(--line);
    background: rgba(255, 255, 255, 0.03);
    margin-bottom: 10px;
  }
  .ico {
    flex: none;
    width: 40px;
    height: 40px;
    border-radius: 12px;
    display: grid;
    place-items: center;
    background: rgba(var(--v-rgb), 0.16);
    color: var(--v);
  }
  .what {
    min-width: 0;
  }
  .what b {
    display: block;
    font-size: 14px;
  }
  .what small {
    display: block;
    color: var(--mute);
    font-size: 12.5px;
    overflow-wrap: anywhere;
  }
  .lat {
    margin-left: auto;
    flex: none;
    font-size: 12px;
    font-weight: 700;
    color: var(--mute);
    background: rgba(255, 255, 255, 0.06);
    padding: 5px 10px;
    border-radius: 999px;
    white-space: nowrap;
  }
  .lat.ok {
    color: var(--ok);
    background: rgba(95, 227, 161, 0.1);
  }
  .lat.warn {
    color: var(--warn);
    background: rgba(255, 198, 92, 0.1);
  }
  .form {
    box-sizing: border-box;
    min-width: 0;
    margin: 0 0 14px;
    padding: 16px;
    border-radius: 16px;
    border: 1px solid var(--line);
    container-type: inline-size;
  }
  .seg { max-width: 100%; box-sizing: border-box; flex-wrap: wrap; }
  .seg button { flex: 1 0 auto; text-align: center; }
  @container (max-width: 335px) {
    .seg { display: flex; }
    .seg button { padding-inline: 7px; }
  }
  @container (max-width: 285px) {
    .seg button:first-child { flex-basis: 100%; box-sizing: border-box; }
  }
  label,
  .lab {
    display: block;
  }
  label .lbl,
  .lab .lbl {
    display: block;
    margin: 14px 0 6px;
  }
  .hint {
    margin: 8px 0 14px;
    font-size: 12px;
    color: var(--dim);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .status {
    margin: 12px 0 0;
    font-size: 12.5px;
    color: var(--mute);
    user-select: text;
    overflow-wrap: anywhere;
  }
  .status.ok {
    color: var(--ok);
  }
  .status.bad {
    color: var(--bad);
  }
</style>

<script lang="ts">
  import ModelPicker from './ModelPicker.svelte';
  // Vision and picture models: they use the LLM address and key unless given their own.
  import { invoke } from '@tauri-apps/api/core';
  import { onMount, tick } from 'svelte';
  import Icon from '../Icon.svelte';
  import { t } from '../i18n';

  interface MediaProviders {
    vision_model: string;
    image_base_url: string;
    image_model: string;
    has_image_key: boolean;
  }

  let { dirty = $bindable(false), busy = $bindable(false), locked = false }: {
    dirty?: boolean;
    busy?: boolean;
    locked?: boolean;
  } = $props();

  let vision = $state('');
  let imageUrl = $state('');
  let imageModel = $state('');
  let imageKey = $state('');
  let hasKey = $state(false);
  let baseline = $state<string>();
  let saving = $state(false);
  let loadError = $state(false);
  let status = $state('');
  let statusKind = $state<'ok' | 'bad'>('ok');
  const values = $derived(JSON.stringify([vision.trim(), imageUrl.trim(), imageModel.trim()]));

  $effect(() => {
    dirty = baseline !== undefined && (values !== baseline || !!imageKey.trim());
    busy = saving;
  });

  $effect(() => {
    void values;
    void imageKey;
    status = '';
  });

  async function load() {
    loadError = false;
    try {
      const m = await invoke<MediaProviders>('get_media_providers');
      vision = m.vision_model;
      imageUrl = m.image_base_url;
      imageModel = m.image_model;
      hasKey = m.has_image_key;
      baseline = values;
    } catch {
      loadError = true;
    }
  }
  onMount(() => { void load(); });

  export async function save(): Promise<boolean> {
    if (baseline === undefined || saving || locked) return false;
    saving = true;
    try {
      await invoke('save_media_providers', {
        visionModel: vision.trim(),
        imageBaseUrl: imageUrl.trim(),
        imageModel: imageModel.trim(),
        imageKey: imageKey.trim() || null,
      });
      if (imageKey.trim()) hasKey = true;
      imageKey = '';
      baseline = values;
      await tick();
      status = t('providers.saved');
      statusKind = 'ok';
      return true;
    } catch (e) {
      status = String(e);
      statusKind = 'bad';
      return false;
    } finally {
      saving = false;
    }
  }
</script>

<div class="prov">
  <div class="ico"><Icon name="mon" size={19} /></div>
  <div class="what"><b>{t('providers.vision')}</b><small>{t('providers.vision_sub')}</small></div>
  <span class="lat" title={vision.trim() || undefined}>{vision.trim() || t('providers.same_model')}</span>
</div>
<div class="prov">
  <div class="ico"><Icon name="star" size={19} /></div>
  <div class="what"><b>{t('providers.image')}</b><small>{t('providers.image_sub')}</small></div>
  <span class="lat" class:ok={!!imageModel.trim()} title={imageModel.trim() || undefined}>{imageModel.trim() || t('providers.off')}</span>
</div>

{#if loadError}
  <p class="status bad" role="alert">{t('providers.load_failed')}</p>
  <button class="bt" onclick={load}>{t('providers.retry')}</button>
{/if}
<fieldset class="form" disabled={saving || locked || baseline === undefined} aria-label={t('providers.more')}>
  <div class="lab">
    <span class="lbl">{t('providers.vision_model')}</span>
    <ModelPicker bind:value={vision} purpose="vision" />
  </div>
  <div class="lab">
    <span class="lbl">{t('providers.image_model')}</span>
    <ModelPicker bind:value={imageModel} purpose="image" baseUrl={imageUrl} />
  </div>
  <label>
    <span class="lbl">{t('providers.image_url')}</span>
    <input class="fld" value={imageUrl} spellcheck="false" oninput={(e) => {
      if (imageUrl.trim() !== e.currentTarget.value.trim()) imageKey = '';
      imageUrl = e.currentTarget.value;
    }} />
  </label>
  <label>
    <span class="lbl">{t('providers.image_key')}</span>
    <input class="fld" type="password" bind:value={imageKey} placeholder={hasKey ? t('providers.key_saved') : ''} autocomplete="off" />
  </label>
  <div class="row">
    <button class="bt pri" onclick={save}>{t('providers.save')}</button>
    {#if status}<span class="status {statusKind}" role="status">{status}</span>{/if}
  </div>
</fieldset>

<style>
  .prov {
    display: flex;
    flex-wrap: wrap;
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
    flex: 1 1 145px;
    overflow-wrap: anywhere;
  }
  .what b {
    display: block;
    font-size: 14px;
  }
  .what small {
    display: block;
    color: var(--mute);
    font-size: 12.5px;
  }
  .lat {
    margin-left: auto;
    flex: none;
    box-sizing: border-box;
    max-width: min(250px, 100%);
    overflow: hidden;
    text-overflow: ellipsis;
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
  .form {
    box-sizing: border-box;
    min-width: 0;
    margin: 0 0 14px;
    padding: 4px 16px 16px;
    border-radius: 16px;
    border: 1px solid var(--line);
  }
  label,
  .lab {
    display: block;
  }
  label .lbl,
  .lab .lbl {
    display: block;
    margin: 12px 0 6px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 14px;
  }
  .status {
    overflow-wrap: anywhere;
    font-size: 12.5px;
    user-select: text;
  }
  .status.ok {
    color: var(--ok);
  }
  .status.bad {
    color: var(--bad);
  }
</style>

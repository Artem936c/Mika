<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { onDestroy } from 'svelte';
  import Icon from '../Icon.svelte';
  import { t, isMessageKey } from '../i18n';

  type Part = { label: string; units: number; skipped: string | null };
  type Coverage = {
    name: string;
    bytes: number | null;
    version: string | null;
    total_parts: number;
    units: number;
    parts: Part[];
    skips: string[];
  };

  let reports = $state<Coverage[]>([]);
  let busy = $state(false);
  let notice = $state('');
  let serial = 0;
  function reason(code: string) {
    const key = 'review.' + code;
    return isMessageKey(key) ? t(key) : t('review.failed');
  }

  async function preview() {
    if (busy) return;
    const requested = ++serial;
    reports = [];
    busy = true;
    notice = '';
    try {
      const result = await invoke<Coverage[]>('review_documents');
      if (requested === serial) reports = result;
    } catch (error) {
      if (requested === serial) notice = String(error);
    } finally {
      if (requested === serial) busy = false;
    }
  }

  async function stop() {
    if (!busy) return;
    ++serial;
    try {
      await invoke('cancel_document_review');
      notice = t('review.stopped');
    } catch (error) {
      notice = String(error);
    } finally {
      busy = false;
    }
  }

  onDestroy(() => { void stop(); });
</script>

<div class="doc-review">
  <div class="head">
    <span class="file"><Icon name="file" size={19} /></span>
    <div class="intro">
      <strong>{t('review.title')}</strong>
      <small>{t('review.local')}</small>
    </div>
    {#if busy}
      <button class="bt" onclick={stop}>{t('review.stop')}</button>
    {:else}
      <button class="bt" onclick={preview}>{t('review.choose')}</button>
    {/if}
  </div>
  <p aria-live="polite">{busy ? t('review.busy') : notice || t('review.description')}</p>
  {#if reports.length > 0}
    {#each reports as report}
      {@const skipped = report.units === 0}
      {@const partial = report.skips.length > 0}
      <details>
        <summary>
          <bdi>{report.name}</bdi>
          <span class:partial class:skipped>
            {skipped ? t('review.skipped') : partial ? t('review.partial') : t('review.ok')}
          </span>
        </summary>
        <div class="meta">
          {#if report.bytes !== null}
            <span>{t('review.kb', { n: Math.ceil(report.bytes / 1024) })}</span>
          {/if}
          {#if report.version}
            <span title={report.version}>{t('review.version', { version: report.version.slice(0, 12) })}</span>
          {/if}
          <span>{t('review.pieces', { n: report.units })}</span>
        </div>
        {#each report.skips as code}
          <div class="why">{reason(code)}</div>
        {/each}
        {#if report.parts.length}
          <ul>
            {#each report.parts as part}
              <li class:omitted={!!part.skipped}>
                <bdi>{part.label}</bdi>
                {#if part.skipped} · {reason(part.skipped)}{/if}
              </li>
            {/each}
          </ul>
        {/if}
        {#if report.parts.length < report.total_parts}
          <small>{t('review.shown', { n: report.parts.length, total: report.total_parts })}</small>
        {/if}
      </details>
    {/each}
    <button class="bt close" onclick={() => { reports = []; }}>{t('review.close')}</button>
  {/if}
</div>

<style>
  .doc-review {
    margin: 12px 0;
    padding: 15px 16px;
    border: 1px solid rgba(var(--v-rgb), .24);
    background: linear-gradient(115deg, rgba(var(--v-rgb), .085), rgba(var(--v-rgb), .018));
    border-radius: 15px;
    font-size: 13px;
    overflow-wrap: anywhere;
    color: var(--ink);
  }
  .head, .meta, ul { display: flex; align-items: center; flex-wrap: wrap; gap: 9px; }
  .head { gap: 12px; }
  .intro { flex: 1 1 auto; }
  strong { font-weight: 600; font-size: 14px; }
  .file {
    width: 37px;
    height: 37px;
    display: grid;
    place-items: center;
    background: rgba(var(--v-rgb), .15);
    color: var(--ink-v);
    border-radius: 11px;
  }
  .meta, p, small { color: var(--ink2); font-size: 12px; line-height: 1.5; }
  p { margin: 10px 0 0; }
  small { display: block; margin-top: 2px; }
  details { margin-top: 9px; border-top: 1px solid var(--line2); }
  summary { padding-top: 9px; cursor: pointer; }
  summary::marker { color: var(--mute); }
  summary span { float: right; color: var(--ok); font-size: 12px; margin-left: 6px; }
  summary::after { content: ''; display: block; clear: both; }
  .partial, .omitted, .why { color: var(--warn); }
  .skipped { color: var(--bad); }
  .meta { margin-top: 6px; gap: 3px 13px; }
  .why { font-size: 12px; margin-top: 7px; }
  ul { max-height: 102px; overflow: auto; margin: 9px 0 0; padding: 0; gap: 5px; }
  li { list-style: none; border-radius: 7px; background: rgba(var(--v-rgb), .09); padding: 4px 7px; font-size: 12px; }
  .close { display: block; margin: 12px 0 0 auto; }
</style>

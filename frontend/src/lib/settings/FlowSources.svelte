<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import Icon from '../Icon.svelte';
  import { dateLocale, t } from '../i18n';
  import { toolLabel } from '../chat';

  type ImportState = 'ready' | 'changed' | 'linked' | 'previous' | 'detached' | 'unavailable' | 'conflict' | 'invalid';
  type Source = {
    version_key: string;
    kind: 'instruction' | 'skill' | 'history';
    name: string;
    source_no: number;
    captured_at: number | null;
    revision: number;
    steps: { tool: string | null; parameters: number[] }[];
    parameter_count: number;
    state: ImportState;
    linked: boolean;
  };

  let { reviewing = $bindable(false) }: { reviewing?: boolean } = $props();
  let sources = $state<Source[]>([]);
  let selected = $state<string[]>([]);
  let loading = $state(false);
  let error = $state('');
  let count = $state<number | null>(null);
  let forget = $state<Source | null>(null);
  let removed = $state<Source['kind'] | null>(null);
  const stepName = (tool: string) => {
    if (tool === 'volume' || tool === 'open_app' || tool === 'get_time') return t(`flow.${tool}`);
    return t(toolLabel(tool));
  };
  const canLink = (s: Source) => s.state === 'ready' || s.state === 'changed';
  const available = $derived(sources.filter(canLink).length);
  type Filter = 'all' | 'available' | 'connected' | 'problems';
  const filters: Filter[] = ['all','available','connected','problems'];
  let filter = $state<Filter>('all');
  const matches = (row: Source, group: Filter) => {
    if (group === 'all') return true;
    if (group === 'available') return canLink(row);
    if (group === 'connected') return row.linked;
    return !canLink(row) && !['linked', 'previous'].includes(row.state);
  };
  const visible = $derived(sources.filter(row => matches(row, filter)));
  const when = (at: number) => new Date(at).toLocaleString(dateLocale(), {
    day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit', second: '2-digit',
  });

  async function review(apply = false, unlink: Source | null = null) {
    if (loading) return;
    reviewing = true;
    filter = 'all';
    loading = true;
    error = '';
    count = null;
    removed = null;
    forget = null;
    try {
      if (unlink) {
        const deleted = await invoke<boolean>('unlink_flow_source', { versionKey: unlink.version_key });
        if (deleted) removed = unlink.kind;
      } else if (apply) {
        count = await invoke<number>('link_flow_sources', { selected: [...selected] });
      }
      sources = await invoke<Source[]>('preview_flow_sources');
    } catch (e) {
      error = String(e);
    } finally {
      selected = [];
      loading = false;
    }
  }

  function back() {
    reviewing = false;
    removed = null;
    forget = null;
    sources = [];
    selected = [];
    count = null;
    error = '';
  }
</script>

{#if !reviewing}
  <section class="launch">
    <div class="glyph"><Icon name="puzzle" size={22} /></div>
    <div class="intro">
      <strong>{t('flow.title')}</strong>
      <p>{t('flow.launch_hint')}</p>
    </div>
    <button class="bt" onclick={() => review()}>{t('flow.launch')}</button>
  </section>
{:else}
  <section class="flows" aria-busy={loading}>
    <header>
      <button class="ib" disabled={loading} aria-label={t('flow.back')} title={t('flow.back')} onclick={back}>
        <Icon name="back" />
      </button>
      <strong>{t('flow.review')}</strong>
      {#if sources.length > 0}
        <select bind:value={filter} aria-label={t('flow.filter')} disabled={loading || !!forget}>
          {#each filters as group}
            {@const total = sources.filter(s => matches(s, group)).length}
            <option value={group} disabled={!total}>{t(`flow.${group}`, { count: total })}</option>
          {/each}
        </select>
      {/if}
      <button class="bt" disabled={loading} onclick={() => review()}>{t('flow.refresh')}</button>
    </header>
    <p>{t('flow.preview')}</p>
    {#if error}<div class="notice problem" role="alert">{error}</div>{/if}
    {#if removed && !loading}
      <div class="notice ok" role="status"><Icon name="check" />{t(removed === 'history' ? 'flow.run_removed' : 'flow.unlinked')}</div>
    {/if}
    {#if count !== null && !loading}
      <div class="notice ok" role="status"><Icon name="check" />{t('flow.success', { count })}</div>
    {/if}
    {#if sources.length}
      <ul>
        {#each visible as row, i (row.version_key)}
          {@const selectable = canLink(row)}
          {@const which = row.kind === 'history' ? t('flow.history', { id: row.source_no }) : t(`flow.${row.kind}`)}
          {@const title = row.kind === 'history' ? which : row.name}
          <li class="source" class:chosen={selected.includes(row.version_key)}>
            {#if selectable}
              <input type="checkbox" id={'flow-' + i} disabled={loading || !!error}
                bind:group={selected} value={row.version_key} aria-label={title} />
            {:else}
              <div class="mark" class:ok={row.state === 'linked'}>
                <Icon name={row.state === 'linked' ? 'check' : row.state === 'previous' ? 'log' : 'alert'} />
              </div>
            {/if}
            <div class="info">
              {#if selectable}
                <label for={'flow-' + i}>{title}</label>
              {:else}
                <b>{title}</b>
              {/if}
              <small>
                {#if row.captured_at}{when(row.captured_at)}{:else}{which} · v{row.revision}{/if}
              </small>
              {#if row.steps.length}
                <div class="steps">
                  {#each row.steps as step, n (n)}
                    {#if n > 0}<span aria-hidden="true">→</span>{/if}
                    <span class="step" title={step.tool ?? undefined}>
                      {step.tool ? stepName(step.tool) : t('flow.unknown')}
                      {#each step.parameters as index (index)}
                        <i>{t('flow.param', { index })}</i>
                      {/each}
                    </span>
                  {/each}
                </div>
              {/if}
            </div>
            <span class="status" class:ok={row.state === 'linked'} class:attention={!selectable && row.state !== 'linked' && row.state !== 'previous'}>
              {t(`flow.${row.state}`)}
              {#if row.linked}
                <button class="unlink" disabled={loading} onclick={() => { forget = row; }}>{t('flow.unlink')}</button>
              {/if}
            </span>
          </li>
        {/each}
      </ul>
      {#if forget}
        <div class="choice">
          <div>
            <b>{forget.name || t('flow.history', { id: forget.source_no })}</b>
            <p>{t(forget.kind === 'history' ? 'flow.unlink_run' : 'flow.unlink_explain')}</p>
          </div>
          <button class="bt" onclick={() => { forget = null; }}>{t('flow.cancel')}</button>
          <button class="bt" onclick={() => review(false, forget)}>{t('flow.confirm_unlink')}</button>
        </div>
      {:else}
      {#if visible.some((row) => row.state === 'conflict')}<p>{t('flow.conflict_hint')}</p>{/if}
      <footer>
        <span>{loading ? t('flow.loading') : t('flow.selected', { count: selected.length, total: available })}</span>
        <button class="bt pri link-selected" disabled={loading || !!error || !selected.length} onclick={() => review(true)}>
          <Icon name="check" />{t('flow.link')}
        </button>
      </footer>
      {/if}
    {:else if !error}
      <div class="empty">{loading ? t('flow.loading') : t('flow.empty')}</div>
    {/if}
  </section>
{/if}

<style>
  .flows { display: flex; flex-direction: column; max-height: max(340px, calc(100cqh - 86px)); }
  .choice { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding-top: 14px; }
  .choice div { flex: 1 1 148px; overflow-wrap: anywhere; }
  .choice p { margin: 3px 0 0; color: var(--ink2); }
  .unlink { background: none; padding: 0; margin: 4px 0 0 auto; display: block; color: var(--ink-v); font-size: 12px; border: 0; cursor: pointer; }
  .unlink:hover { text-decoration: underline; }
  .launch, .flows {
    border-radius: 17px;
    padding: 15px;
    background: linear-gradient(126deg, rgba(var(--v-rgb), .105), rgba(var(--v-rgb), .015));
    border: 1px solid rgba(var(--v-rgb), .27);
    color: var(--ink);
    font-size: 13px;
  }
  .launch, header, .notice, footer, .steps { display: flex; align-items: center; gap: 10px; }
  .launch { flex-wrap: wrap; gap: 13px; margin-bottom: 18px; }
  .intro { flex: 1 1 230px; }
  .glyph, .mark { display: grid; place-items: center; }
  .glyph { width: 42px; height: 42px; border-radius: 13px; color: var(--ink-v); background: rgba(var(--v-rgb), .16); }
  strong { font-size: 15px; font-weight: 780; }
  header { flex-wrap: wrap; }
  header strong { flex: 1; }
  select {
    border: 1px solid var(--line2);
    border-radius: 11px;
    padding: 8px 10px;
    background: var(--island);
    color: var(--ink2);
    font: inherit;
    cursor: pointer;
  }
  p { color: var(--ink2); line-height: 1.5; margin: 10px 0 13px; }
  .launch p { margin: 4px 0 0; }
  .notice { margin-bottom: 10px; padding: 9px 12px; border-radius: 11px; background: rgba(95, 227, 161, .07); }
  .problem { color: var(--bad); background: rgba(255, 107, 125, .08); }
  ul {
    list-style: none;
    margin: 0;
    padding: 0 7px 0 0;
    display: grid;
    gap: 6px;
    grid-auto-rows: max-content;
    overflow-y: auto;
    min-height: 88px;
    scrollbar-width: thin;
    scrollbar-color: rgba(var(--v-rgb),.6) transparent;
  }
  .source {
    display: grid;
    grid-template-columns: 19px minmax(0, 1fr) auto;
    align-items: start;
    gap: 11px;
    padding: 12px;
    border-radius: 13px;
    background: rgba(0,0,0,.17);
    border: 1px solid transparent;
    overflow-wrap: anywhere;
  }
  .chosen { background: rgba(var(--v-rgb), .11); border-color: rgba(var(--v-rgb), .46); }
  input { accent-color: var(--v); cursor: pointer; margin: 0; width: 17px; height: 17px; }
  label, b { font-size: 14px; line-height: 1.3; font-weight: 700; }
  label { cursor: pointer; }
  small { display: block; margin-top: 3px; font-size: 12px; color: var(--ink2); }
  .steps { margin-top: 8px; flex-wrap: wrap; gap: 5px; font-size: 12px; color: var(--mute); }
  .step { color: var(--ink-v); border-radius: 7px; padding: 3px 7px; background: rgba(var(--v-rgb), .11); }
  .step i { font-style: normal; color: var(--ink2); margin-left: 5px; border-left: 1px solid var(--line2); padding-left: 5px; }
  .status { max-width: 155px; font-size: 12px; text-align: right; line-height: 18px; color: var(--ink2); }
  .attention, .mark { color: var(--warn); }
  .ok { color: var(--ok); }
  .empty { text-align: center; padding: 23px 0; color: var(--mute); }
  footer { flex-wrap: wrap; justify-content: space-between; margin-top: 14px; color: var(--ink2); }
</style>

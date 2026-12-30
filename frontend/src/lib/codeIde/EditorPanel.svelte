<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { t, isMessageKey } from '../i18n';
  import type { SourceFile, Report } from '../projectView';
  import Icon from '../Icon.svelte';
  import WindowChoice from './WindowChoice.svelte';
  import DebugTrace from './DebugTrace.svelte';
  import { debugBusy, EditorAccess, products, type State } from './session';

  let { session, file, folder, updated }: {
    session: number; file: SourceFile; folder: string; updated: (report: Report) => void;
  } = $props();
  let panel = $state.raw<State>({ busy: false, code: '', status: null, error: '', done: '' });
  let bridge: EditorAccess;
  let line = $state<number | undefined>(1);
  const phase = $derived(panel.status?.phase);
  const view = $derived(panel.status?.view);
  const doc = $derived(view?.document);
  const features = $derived(doc?.features);
  const platform = $derived(doc?.identity.jetbrains);
  const env = $derived(doc?.environment);
  const solution = $derived(doc?.identity.solution);
  const unavailable = $derived([
    !features?.diagnostics && t('ide.diagnostics'), !features?.tests && t('ide.checks'),
    !features?.debug && t('ide.debug'), !features?.edit && t('ide.edit'),
  ].filter(Boolean).join(' · '));

  function reason(value: string) {
    const key = 'ide.' + value;
    return isMessageKey(key) ? t(key) : t('ide.invalid');
  }

  onMount(() => {
    bridge = new EditorAccess(session, file.id, (command, args) => invoke(command, args), next => {
      if (next.status?.view?.document.version !== panel.status?.view?.document.version || next.status?.view?.line !== panel.status?.view?.line) {
        line = next.status?.view?.line ?? 1;
      }
      panel = next;
    }, updated);
    const tick = setInterval(() => { void bridge.poll(); }, 750);
    return () => { clearInterval(tick); void bridge.disconnect(); };
  });
</script>

<section class="editor-panel" aria-label={t('ide.open')} aria-busy={panel.busy}>
  <div class="bar">
    <div class="location">
      <bdi>{file.path}</bdi>
      <small>{folder}</small>
    </div>
    {#if phase}
      <button class="bt" onclick={() => bridge.disconnect()}>{t('ide.disconnect')}</button>
    {/if}
  </div>
  {#if panel.error}<p role="alert" class="issue">{reason(panel.error)}</p>{/if}
  {#if !phase}
    <div class="content">
      <h4><Icon name="plug" />{t('ide.open')}</h4>
      <p>{t('ide.intro')}</p>
      <small>{t('ide.scope')}</small>
      <button class="bt pri connect" disabled={panel.busy} onclick={() => bridge.connect()}>{t('ide.connect')}</button>
      <WindowChoice {session} file={file.id}/>
    </div>
  {:else if phase === 'pairing'}
    <div class="content" role="status">
      <h4>{t('ide.pairing')}</h4>
      <p>{t('ide.pair_help')}</p>
      <small>{t('ide.pair_code')}</small>
      <code class="credential">{panel.code}</code>
      <small><Icon name="shield" size={13}/>{t('ide.pair_private')}</small>
    </div>
  {:else if phase === 'changed'}
    <div class="content">
      <p>{t('ide.changed')}</p>
      <button class="bt pri" disabled={panel.busy} onclick={() => bridge.act({kind:'read'})}>{t('ide.read')}</button>
    </div>
  {:else if view && doc && features}
    <div class="content">
      <div class="bar">
        <h4>{platform ? products[platform.product] : doc.identity.product === 'visual_studio' ? 'Visual Studio' : 'VS Code'} <span>{t('ide.version', {n: doc.version})}</span>
          <span class:warn={doc.dirty}>{t(doc.dirty ? 'project.dirty' : 'ide.clean')}</span>
        </h4>
        <button class="bt" disabled={panel.busy} onclick={() => bridge.act({kind:'read'})}>{t('ide.read')}</button>
      </div>
      <small>{t('ide.editor', {window: doc.identity.window.slice(0, 8), pid: doc.identity.pid})}</small>
      {#if solution}
        <small>{t('ide.solution')} · <bdi>{solution.solution}</bdi></small>
        <small><bdi>{solution.configuration}</bdi> · <bdi>{solution.platform}</bdi></small>
        <small>{t('ide.project')} · <bdi>{solution.project}</bdi></small>
        <small><bdi>{solution.project_configuration}</bdi> · <bdi>{solution.project_platform}</bdi></small>
        {#if solution.process}<small>{t('ide.paused', {pid: solution.process})}</small>{/if}
      {/if}
      {#if platform && env}
        <small>{t('ide.build')} · <bdi>{platform.build}</bdi></small>
        <small>{t('ide.module')} · <bdi>{platform.module ?? t('ide.no_module')}</bdi></small>
        {#if platform.configuration}
          <small>{t('ide.active_config')} · <bdi>{platform.configuration.name}</bdi> · <bdi>{platform.configuration.kind}</bdi></small>
        {/if}
        {#if env.indexing}
          <p class="warn">{t('ide.indexing')}</p>
        {:else if !env.modules.includes(platform.language)}
          <p class="warn">{t('ide.no_language')}</p>
        {:else if !env.symbols}
          <small>{t('ide.no_index')}</small>
        {/if}
        {#if view.dialect}
          <small>{t('ide.dialect')} · <bdi>{view.dialect}</bdi>. {t('ide.no_sql')}</small>
        {/if}
      {/if}
      {#if view.selected}
        <h5>{t('ide.selection', {line: view.line})}</h5>
        <pre>{view.selected}</pre>
        {#if view.truncated}<small>{t('project.limited')}</small>{/if}
      {:else}
        <p>{t('ide.empty', {line: view.line})}</p>
      {/if}
      {#if features.reveal}
        <div class="actions">
          <input type="number" min="1" max={view.line_count} bind:value={line} aria-label={t('ide.line')} />
          <button class="bt" disabled={panel.busy || !line || !Number.isInteger(line) || line < 1 || line > view.line_count}
            onclick={() => bridge.act({kind:'reveal',line: line!})}>{t('ide.go')}</button>
        </div>
      {/if}
      {#if view.debug_possible && !view.proposal}
        <DebugTrace trace={view.debug} busy={panel.busy} act={action => bridge.act(action)} />
      {/if}
      {#if doc.dirty}
        <p class="warn">{t('ide.dirty')}</p>
        <button class="bt" disabled={panel.busy || file.editor === doc.version}
          onclick={() => bridge.act({kind:'import'})}>{t('ide.import')}</button>
      {:else if view.proposal}
        {@const proposal = view.proposal}
        <div class="compare">
          <div><small>{t('ide.before')} · {proposal.old_hash.slice(0,8)}</small><pre>{proposal.before}</pre></div>
          <div><small>{t('ide.after')} · {proposal.new_hash.slice(0,8)}</small><pre>{proposal.after}</pre></div>
        </div>
        <p>{t('ide.apply_help')}</p>
        <button class="bt pri" disabled={panel.busy} onclick={() => bridge.act({kind:'apply',proposal:proposal.id})}>{t('ide.apply')}</button>
      {:else if features.edit && view.selected && !view.truncated}
        <button class="bt" disabled={panel.busy || debugBusy(view.debug) || view.debug?.phase === 'unknown'} onclick={() => bridge.act({kind:'offer'})}>{t('ide.offer')}</button>
      {/if}
      {#if ['reveal','import','apply'].includes(panel.done)}
        <p role="status" class="ok">{t(panel.done === 'import' ? 'ide.imported' : panel.done === 'apply' ? 'ide.applied' : 'ide.revealed')}</p>
      {/if}
      {#if features.diagnostics}
        <h5>{t('ide.diagnostics')}</h5>
        {#each view.diagnostics as item}
          <button class="reference" disabled={panel.busy || !features.reveal}
            onclick={() => bridge.act({kind:'reveal',line:item.line})}>
            <span class:issue={item.error}>{item.line}</span><bdi>{item.message}</bdi>
          </button>
        {:else}<small>{t('ide.diag_empty')}</small>{/each}
      {/if}
      {#if platform && env && !env.indexing}
        {#if view.configurations?.length}
          <h5>{t('ide.configurations')}</h5>
          {#each view.configurations as entry}
            <small><bdi>{entry.name}</bdi> · <bdi>{entry.kind}</bdi></small>
          {/each}
        {/if}
        {#if env.symbols && view.symbols?.length}
          <h5>{t('ide.symbols')}</h5>
          {#each view.symbols as item}
            <button class="reference" disabled={panel.busy || !features.reveal}
              onclick={() => bridge.act({kind:'reveal',line:item.line})}>
              <span>{item.line}</span><bdi>{item.name}</bdi>
            </button>
          {/each}
        {/if}
      {/if}
      {#if view.paused_line}
        <button class="reference" disabled={panel.busy || !features.reveal}
          onclick={() => bridge.act({kind:'reveal',line:view!.paused_line!})}>
          <span>{view.paused_line}</span><bdi>{t('ide.pause_position')}</bdi>
        </button>
      {/if}
      {#if view.tests.length}
        <h5>{t('ide.tests')}</h5>
        <small>{t('ide.hints')}</small>
        {#each view.tests as item}
          <button class="reference" disabled={panel.busy || !features.reveal}
            onclick={() => bridge.act({kind:'reveal',line:item.line})}>
            <span>{item.line}</span><bdi>{item.name}</bdi>
          </button>
        {/each}
      {/if}
      {#if view.stack}
        <h5>{t('ide.stack', {pid: view.stack.pid})}</h5>
        <small>{t('ide.stack_scope')}</small>
        {#each view.stack.frames as item}
          <button class="reference" disabled={panel.busy || !features.reveal}
            onclick={() => bridge.act({kind:'reveal',line:item.line})}>
            <span>{item.line}</span><bdi>{item.name}</bdi>
          </button>
        {/each}
      {/if}
      {#if unavailable}<small class="limits">{t('ide.unavailable')} · {unavailable}</small>{/if}
    </div>
  {/if}
</section>

<style>
  .editor-panel {
    border-radius: 15px; border: 1px solid var(--line2); background: rgba(var(--v-rgb), .035);
    margin-top: 13px; padding: 14px; overflow-wrap: anywhere; line-height: 1.45;
  }
  .bar, h4, .actions, .reference { display: flex; align-items: center; gap: 8px; }
  .bar { justify-content: space-between; flex-wrap: wrap; }
  .location { min-width: 0; flex: 1; font-weight: 700; }
  .bar small, small, p { color: var(--ink2); font-weight: 400; }
  .content {
    margin-top: 13px; border-top: 1px solid var(--line); padding: 13px 5px 5px 0;
    max-height: clamp(230px, calc(100cqh - 227px), 650px); overflow-y: auto; scrollbar-width: thin;
  }
  h4 { font-size: 14px; margin: 0; flex-wrap: wrap; }
  h4 span, small { display: block; font-size: 12px; color: var(--ink2); }
  h4 span { font-weight: 500; }
  h5 { font-size: 13px; margin: 15px 0 6px; }
  small :global(i) { vertical-align: -2px; margin-right: 5px; }
  .bt { font-size: 12px; padding: 7px 10px; white-space: normal; }
  .connect, .actions, .limits, .compare { margin: 12px 0 0; }
  .actions { margin-bottom: 12px; flex-wrap: wrap; }
  input { width: 72px; border: 1px solid var(--line2); border-radius: 8px; padding: 7px; background: var(--panel); color: var(--ink); }
  .credential, pre {
    font: 12px/1.6 'Cascadia Code', Consolas, monospace; user-select: text; white-space: pre-wrap;
    color: var(--ink-v); border-radius: 9px; background: rgba(0,0,0,.21); padding: 9px 11px; margin: 6px 0;
    display: block; max-height: 190px; overflow: auto;
  }
  .credential { font-size: 14px; user-select: all; }
  .reference { font: inherit; font-size: 12px; text-align: left; border: 0; cursor: pointer; width: 100%;
    background: none; padding: 6px; border-radius: 7px; color: var(--ink); }
  .reference:hover { background: rgba(var(--v-rgb), .12); }
  .reference span { color: var(--ink-v); min-width: 26px; }
  .compare { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%,200px),1fr)); gap: 8px; }
  .warn { color: var(--warn); }
  .issue, .reference .issue { color: var(--bad); }
  .ok { color: var(--ok); }
</style>

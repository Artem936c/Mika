<script lang="ts">
  import {onMount,untrack} from 'svelte';
  import {t} from '../i18n';
  import Icon from '../Icon.svelte';
  import {watchProjectFilter} from './session';
  import type {Phase} from './evidence';
  import {checkInspection,type Inspection} from './inspection';

  let {run,busy,read,repair,transfer,undo,restart}:{
    run:Inspection;busy:boolean;
    read:(phase:Phase,id:number,line:number|null)=>void;
    repair:(files:number[])=>void;transfer:()=>void;undo:()=>void;restart:()=>void
  }=$props();
  const verdict=$derived(checkInspection(run));
  const initial=$derived(run.checks[0]);
  const full=$derived(run.checks.find(p=>p.phase==='full'));
  const plan=$derived(run.plan);
  const scan=$derived(plan.action==='scan');
  const failed=$derived(verdict==='failed');
  const canFix=$derived(failed && scan && !run.issue && initial?.issues.some(f=>f.proposed));
  const canTransfer=$derived(verdict==='verified' && plan.action==='repair');
  const canUndo=$derived(verdict==='verified' && run.written && !run.restored);
  const selected=$derived(run.checks.find(c=>c.phase===stage)??initial);
  const removed=$derived(initial && full ? initial.issues.filter(e=>!full.issues.some(f=>f.id===e.id)).length : 0);
  const added=$derived(initial && full ? full.issues.filter(e=>!initial.issues.some(f=>f.id===e.id)).length : 0);
  let stage=$state<Phase>(untrack(()=>run.checks.find(c=>c.phase==='full')?.phase??'before'));
  let errors=$state(untrack(()=>run.verdict==='failed'));
  let choices=$state<number[]>(untrack(()=>
    run.checks[0]?.issues.filter(f=>f.proposed).slice(0,16).map(f=>f.id)??[]));
  const visible=$derived(selected?.files.filter(id=>!errors || selected.issues.some(i=>i.id===id))??[]);
  const message=$derived.by(()=>{
    if(run.restored && verdict==='verified')return t('parser.restored');
    if(canUndo)return t('parser.published');
    if(verdict==='verified')return t(plan.types?'parser.type_verified':'parser.verified');
    if(verdict==='already_passing')return t(plan.types?'parser.type_clean':'parser.clean');
    if(failed && scan)return t(plan.types?'parser.type_scan_issues':'parser.scan_issues');
    return verdict?t(`code.verdict.${verdict}`):t('code.queued');
  });
  onMount(()=>watchProjectFilter(run.job,value=>{errors=value;}));
</script>

<div data-inspect-report={verdict}>
  <div class="row">
    <b role="status" class:warn={verdict!=='verified' && verdict!=='already_passing'}>{message}</b>
    {#if !canUndo}<button class="bt" disabled={busy} onclick={restart}>{t('code.repeat')}</button>{/if}
  </div>
  {#if full?.complete && initial?.complete}
    <div class="counts">
      <span>{t('parser.removed',{n:removed})}</span>
      <span>{t('parser.left',{n:full.issues.length})}</span>
      <span>{t('parser.added',{n:added})}</span>
    </div>
  {/if}
  {#if selected}
    <div class="steps">
      {#each run.checks as pass}
        <button aria-pressed={pass===selected} data-inspect-pass={pass.phase} onclick={()=>stage=pass.phase}>
          {t(`parser.${pass.phase}`)}
          <span class:warn={pass.issues.length>0 || !pass.complete}>
            {pass.complete?pass.files.length-pass.issues.length:'?'}/{pass.files.length}
          </span>
        </button>
      {/each}
    </div>
    {#if canTransfer || canUndo}
      <div class="row">
        {#if canTransfer}
          <button data-inspect-transfer class="bt pri" disabled={busy} onclick={transfer}>{t('parser.inspect_transfer')}</button>
        {:else}
          <button data-inspect-undo class="bt" disabled={busy} onclick={undo}>{t('parser.undo')}</button>
        {/if}
      </div>
    {/if}
    <div class="row">
      <div class="tabs">
        <button aria-pressed={!errors} onclick={()=>errors=false}>{t('code.all')}</button>
        <button aria-pressed={errors} onclick={()=>errors=true}>{t('code.errors')} · {selected.issues.length}</button>
      </div>
      <small>{selected.version.slice(0,12)}</small>
    </div>
    {#if selected.issues.length}<small>{t('parser.first')}</small>{/if}
    {#if !selected.complete}
      <p class="warn">{t('code.verdict.incomplete')}</p>
    {:else if !visible.length}
      <p>{t('parser.no_errors')}</p>
    {:else}
      <div class="entries">
        {#each visible as id (id)}
          {@const file=plan.files.find(f=>f.id===id)}
          {@const item=selected.issues.find(issue=>issue.id===id)}
          {@const line=item?.error.line??plan.changes.find(c=>c.id===id)?.line??null}
          {#if file}
            <article>
              <button class="file" data-inspect-row={id} aria-label={t('parser.source')+' · '+file.path}
                disabled={busy} onclick={()=>read(selected.phase,id,line)}>
                <bdi>{file.path}</bdi>
                {#if line}
                  <span>{t('parser.line',{n:line})}{item?.error.column ? ' · '+item.error.column : ''} <Icon name="chevron-right" size={13}/></span>
                {:else}
                  <span>{item?t('parser.source'):t(plan.types?'parser.type_passed':'parser.passed')} <Icon name="chevron-right" size={13}/></span>
                {/if}
              </button>
              {#if item}
                <bdi class="warn">{item.error.code} · {item.error.message}</bdi>
                {#if item.proposed}
                  {#if item.proposed.line!==item.error.line}
                    <small>{t('parser.change_line',{n:item.proposed.line})}</small>
                  {/if}
                  <pre class="old">− {item.proposed.before}</pre>
                  <pre class="new">+ {item.proposed.after}</pre>
                  {#if canFix}
                    <label>
                      <input type="checkbox" bind:group={choices} value={item.id} disabled={busy}/>
                      {t('parser.include')}
                    </label>
                  {/if}
                {:else}
                  <small>{t('parser.no_fix')}</small>
                {/if}
              {/if}
            </article>
          {/if}
        {/each}
      </div>
    {/if}
    {#if canFix}
      {#if choices.length>16}<p class="warn">{t('parser.max')}</p>{/if}
      <button data-inspect-repair class="bt pri" disabled={busy || !choices.length || choices.length>16}
        onclick={()=>repair([...choices])}>{t('parser.inspect_fix')} · {choices.length}</button>
    {/if}
  {/if}
  <p>{t(plan.types?'parser.type_scope':'parser.scope')}</p>
  <details>
    <summary>{t('code.log')}</summary>
    <code>{t('project.version')} · {plan.version}</code>
    {#if plan.after}<code>→ {plan.after}</code>{/if}
    {#if plan.types}
      <code>TypeScript {plan.types.compiler} · {t('parser.source_map')} · {plan.types.map_sha256}</code>
      {#if plan.types.after_sha256}<code>→ {plan.types.after_sha256}</code>{/if}
    {/if}
    <div class="tools">
      {#each plan.tools as tool}
        <code><bdi>{tool.path}</bdi></code>
        <small>SHA-256 · {tool.sha256}</small>
      {/each}
    </div>
    {#if run.product_sha256}<code>{t('parser.product')} · {run.product_sha256}</code>{/if}
    {#each [...run.probes,...(run.build?[run.build]:[]),...run.checks.map(c=>c.log)] as log}
      <details>
        <summary>{log.program.split(/[\\/]/).pop()} · {log.transcript.elapsed_ms} ms · {log.transcript.end} · {log.transcript.exit??'?'}</summary>
        <code>{log.program} {JSON.stringify(log.args)}</code>
        <code>PID {log.transcript.pid??'?'} · {log.folder}</code>
        <pre>{log.transcript.stdout}{log.transcript.stderr}</pre>
      </details>
    {/each}
  </details>
</div>

<style>
  .row,.counts,.tabs,.steps { display:flex; flex-wrap:wrap; align-items:center; gap:5px 8px; }
  .row { justify-content:space-between; margin-bottom:6px; }
  .counts { color:var(--ink2); font-size:11px; margin-bottom:6px; }
  .steps { margin:6px 0; gap:4px; }
  button { font-size:12px; padding:6px 8px; }
  button:not(.bt) { background:none; cursor:pointer; color:var(--ink2); border:none; font:inherit; border-radius:7px; }
  .steps button:not(.bt),.tabs button:not(.bt) { font-size:12px; }
  .steps button:not(.bt) { display:flex; gap:6px; flex:1; flex-wrap:wrap; justify-content:center; border:1px solid var(--line); }
  button[aria-pressed=true]:not(.bt) { color:var(--ink-v); background:rgba(var(--v-rgb),.14); }
  .warn { color:var(--warn); }
  .entries { max-height:320px; overflow:auto; scrollbar-width:thin; margin:5px 0; }
  article { border-top:1px solid var(--line); padding:5px 0; }
  .file { display:flex; justify-content:space-between; align-items:center; width:100%; text-align:left; gap:8px; }
  .file bdi { color:var(--ink); overflow-wrap:anywhere; }
  .file span { display:inline-flex; gap:4px; align-items:center; flex:none; font-size:11px; color:var(--ink-v); }
  .file:hover { background:rgba(var(--v-rgb),.08); }
  label { display:flex; align-items:center; gap:7px; font-size:12px; color:var(--ink2); cursor:pointer; }
  input { width:15px; height:15px; margin:0; accent-color:var(--v); }
  code,pre { display:block; color:var(--ink2); padding:4px 7px; margin:3px 0; user-select:text;
    font:12px/1.5 Consolas,'Cascadia Code',monospace; white-space:pre-wrap; overflow-wrap:anywhere; }
  .tools,pre { max-height:180px; overflow:auto; background:rgba(0,0,0,.15); scrollbar-width:thin; }
  .old { color:var(--bad); }
  .new { color:var(--ok); }
  p { font-size:12px; color:var(--ink2); margin:7px 0; }
  small { font-size:11px; color:var(--mute); }
  details { margin:8px 0; }
  summary { cursor:pointer; color:var(--ink-v); }
</style>

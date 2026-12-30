<script lang="ts">
  import {t} from '../i18n';
  import CodeNotes from './CodeNotes.svelte';
  import ProjectChanges from './ProjectChanges.svelte';
  import ProjectPublish from './ProjectPublish.svelte';
  import {watchProjectFilter} from './session';
  import {canShow, counts, hold, sequence, type Phase, type Run} from './evidence';

  let {run,session,root,lost,refresh}:{
    run:Run;session:number;root:number;lost:(key:number)=>void;refresh:()=>void
  } = $props();
  const canSelect=$derived(!!run.diff && (run.verdict==='verified' || run.verdict==='changed') &&
    canShow({...run,verdict:'verified'})==='verified');
  let mode = $state<'proof'|'cases'|'log'|'contract'|'changes'|'publish'>('proof');
  let phase = $state<Phase>('before');
  let failures = $state(false);
  let focused = $state('');
  const target=$derived(run.contract?'at_600':hold);
  let command = $state(0);
  const result = $derived(run.tests.find(test => test.phase===phase) ?? run.tests.at(-1));
  const job = $derived(run.job);
  $effect(()=>watchProjectFilter(job,(value)=>{
    failures=value;
    phase='before';
    focused=target;
    mode='cases';
  }));
  const items = $derived(result ? sequence(result,failures) : []);
  const item = $derived(items.find(row => row.id===focused) ?? items[0]);
  const sample = $derived(run.samples.find(s => s.id===item?.id));
  const logs = $derived([...run.probes, ...run.tests.flatMap(test=>test.log),...(run.contract?.checks.map(check=>check.log)??[])]);
  const log = $derived(logs[command] ?? logs.at(-1));
  const proof = $derived(run.tests.find(test=>test.phase==='before'));
  const event = $derived(proof?.cases.find(c=>c.id===hold));
  const reproduced = $derived(proof?.report_complete && event?.state==='failed' && event.actual===65);
  const hasPair = $derived(run.tests.some(test=>test.phase==='full' && test.report_complete &&
    test.cases.some(c=>c.id==='two_physical_presses' && c.state==='passed')));
</script>

<article class="review" data-review>
  <div class="stages">
    {#each run.tests as test}
      {@const score = counts(test)}
      <button class:bad={score.failed>0 || score.ignored>0 || !test.report_complete}
        class:selected={test.phase===phase && mode==='cases'}
        onclick={()=>{phase=test.phase;mode='cases';focused=target;}}>
        <span>{t(`code.phase.${test.phase}`)}</span>
        <b>{score.passed}<small> / {score.total}</small></b>
      </button>
    {/each}
  </div>
  <div class="views">
    {#each ['proof','cases','log'] as view}
      <button aria-pressed={mode===view} onclick={()=>mode=view as typeof mode}>
        {view==='proof'?t('code.proof'):view==='cases'?t('code.cases'):t('code.log')}
      </button>
    {/each}
    {#if run.contract}
      <button aria-pressed={mode==='contract'} onclick={()=>mode='contract'}>{t('contract.tab')}</button>
    {/if}
    {#if canSelect}
      <button aria-pressed={mode==='changes'} onclick={()=>mode='changes'}>{t('changes.tab')}</button>
      <button aria-pressed={mode==='publish'} onclick={()=>mode='publish'}>{t('publish.tab')}</button>
    {/if}
    <small title={run.run}>#{run.job}</small>
  </div>

  {#if mode==='proof'}
    {#if run.contract && proof?.report_complete && proof.cases.some(c=>c.id==='at_600' && c.state==='failed' && c.actual===-1)}
      <div class="trace" aria-label={t('code.events')}>
        <code>D0</code><i></i><code>U150</code><i></i><code class="signal">D600</code>
      </div>
      <p><b>{t('contract.interval',{count:counts(proof).failed})}</b><br/>{t('contract.note_boundary')}</p>
    {:else if reproduced}
      <div class="trace" aria-label={t('code.events')}>
        {#each ['D0','D65','D120','U400'] as event,i}
          <code class:signal={i===1}>{event}</code>
          {#if i<3}<i></i>{/if}
        {/each}
      </div>
      <p><b>65 {t('code.ms')} · {t('code.held')}</b><br/>{t('code.diagnosis')}</p>
    {/if}
    {#if run.diff}
      {@const change = run.diff}
      <div class="diff">
        <div class="file">
          <bdi>{change.path}</bdi>
          <small title={change.before + ' → ' + change.after}>{change.before.slice(0,7)} → {change.after.slice(0,7)}</small>
        </div>
        <div class="lines" data-read-only-diff>
          {#each change.context as line,i}
            <div><span>{change.start-change.context.length+i}</span><code>  {line}</code></div>
          {/each}
          {#each change.removed ?? [] as line,i}
            <div class="deletion"><span>{change.start+i}</span><code>− {line}</code></div>
          {/each}
          {#each change.added as line,i}
            <div class="addition"><span>{change.start+i}</span><code>+ {line}</code></div>
          {/each}
          {#each change.following as line,i}
            <div><span>{change.start+change.added.length+i}</span><code>  {line}</code></div>
          {/each}
        </div>
      </div>
    {:else if !reproduced}
      <p>{t('code.no_diff')}</p>
    {/if}
    {#if hasPair}<p>{t('code.pair')}</p>{/if}
    <small>{t('code.unchanged')}</small>
  {:else if mode==='publish' && canSelect}
    {#key run.run}
      <ProjectPublish {run} {session} {root} {lost}/>
    {/key}
  {:else if mode==='changes' && canSelect}
    {#key run.run}
      <ProjectChanges {run} {session} {root} {lost} {refresh}/>
    {/key}
  {:else if mode==='contract' && run.contract}
    <CodeNotes notes={run.contract.plan.review} plan={run.contract.plan} proof={run.contract}/>
  {:else if mode==='cases'}
    {#if result}
      {@const totals=counts(result)}
      <div class="tools">
        <button aria-pressed={!failures} onclick={()=>failures=false}>{t('code.all')}</button>
        <button aria-pressed={failures} onclick={()=>failures=true}>{t('code.errors')}</button>
        <small>{t('code.excluded',{filtered:result.filtered,ignored:totals.ignored})}</small>
      </div>
      {#if item && sample}
        <div class="detail">
          <code>{item.id}</code>
          <code>{sample.events || '∅'}</code>
          <span>{t('code.expected')} {sample.expected}</span>
          <span>{t('code.actual')} {item.actual ?? '—'}</span>
          <span>{t('code.exit')} {result.exit ?? '—'}</span>
        </div>
      {/if}
      <div class="list">
        {#each items as row}
          <button class:chosen={item?.id===row.id} aria-pressed={item?.id===row.id} onclick={()=>focused=row.id}>
            <code>{row.id}</code><span class:ok={row.state==='passed'}>{t(`code.case.${row.state}`)}</span>
          </button>
        {:else}
          <p>{t(failures && result.report_complete && totals.passed===totals.total ? 'code.no_errors':'code.no_records')}</p>
        {/each}
      </div>
    {:else}
      <p>{t('code.no_records')}</p>
    {/if}
  {:else if log}
    <select aria-label={t('code.command')} bind:value={command}>
      {#each logs as row,i}
        <option value={i}>{i+1} · {row.program.split(/[\\/]/).at(-1)} · {row.args.slice(0,5).join(' ')}</option>
      {/each}
    </select>
    <div class="facts">
      <span>{t('code.exit')} {log.transcript.exit ?? '—'}</span>
      <span>{log.transcript.elapsed_ms} {t('code.ms')}</span>
      {#if log.transcript.pid !== null}
        <span>PID {log.transcript.pid}</span>
        <span>{t(log.transcript.tree_empty?'code.tree_empty':'code.unconfirmed')}</span>
      {/if}
    </div>
    {#if !log.transcript.complete || log.transcript.redacted}
      <p class="warn">{t(log.transcript.redacted?'code.redacted':'code.cut')}</p>
    {/if}
    <pre>{log.folder}{'\n'}{log.program}{'\n'}{JSON.stringify(log.args)}{'\n\n'}{log.transcript.stdout}{'\n'}{log.transcript.stderr}</pre>
    <small>{t('code.local_log')}</small>
  {:else}
    <p>{t('code.no_records')}</p>
  {/if}

  <details>
    <summary>{t('code.versions')}</summary>
    <dl>
      <dt>{t('code.run')}</dt><dd>{run.run}</dd>
      <dt>{t('code.suite')}</dt><dd>{run.suite}</dd>
      {#each run.tests as step}
        <dt>{t(`code.phase.${step.phase}`)}</dt><dd>{step.version}</dd>
      {/each}
    </dl>
    {#each run.history as row}
      <p>{row.run.slice(0,8)} · {t(`code.verdict.${row.verdict}`)} · {row.fixed}/48</p>
      {#if row.failed.length}<code>{row.failed.join(', ')}</code>{/if}
    {/each}
  </details>
</article>

<style>
  .review { min-width:0; font-size:12px; }
  button { appearance:none; color:var(--ink2); cursor:pointer; font:inherit; padding:6px 9px; border:0; border-radius:8px; background:none; }
  button:hover,button[aria-pressed=true] { background:rgba(var(--v-rgb),.14); color:var(--ink-v); }
  .stages { display:grid; grid-template-columns:repeat(4,minmax(0,1fr)); gap:6px; }
  .stages button { display:flex; flex-direction:column; align-items:flex-start; border:1px solid var(--line2); padding:7px 9px; min-width:0; text-align:left; }
  .stages button.selected { border-color:var(--v); background:rgba(var(--v-rgb),.08); }
  .stages span { font-size:11px; }
  .stages b { font-size:18px; font-variant-numeric:tabular-nums; color:var(--ok); font-weight:640; }
  .stages .bad b, .warn { color:var(--warn); }
  small { color:var(--mute); font-size:11px; font-weight:400; }
  .views,.tools,.file,.trace,.facts,.detail,.list button { display:flex; align-items:center; gap:6px; }
  .views { padding:11px 0 7px; border-bottom:1px solid var(--line); margin-bottom:9px; }
  .views small,.tools small,.file small { margin-left:auto; }
  .views,.tools,.facts,.detail { flex-wrap:wrap; }
  .trace { margin-top:12px; gap:0; max-width:340px; }
  .trace i { width:24px; border-top:1px solid var(--line2); }
  .trace code { padding:3px 7px; background:rgba(255,255,255,.05); border-radius:5px; color:var(--ink2); }
  .trace .signal { color:var(--warn); border:1px solid currentColor; }
  p { margin:8px 0; color:var(--ink2); }
  b { color:var(--ink); }
  code,pre,dd { user-select:text; font-family:Consolas,'Cascadia Code',monospace; }
  .diff { border:1px solid var(--line); border-radius:10px; overflow:hidden; margin:8px 0; }
  .file { background:rgba(255,255,255,.03); padding:7px 10px; flex-wrap:wrap; }
  .lines { overflow:auto; padding:5px 0; background:rgba(0,0,0,.14); scrollbar-width:thin; }
  .lines div { display:flex; min-width:max-content; line-height:1.55; }
  .lines span { color:var(--mute); flex:none; width:34px; padding-right:8px; text-align:right; font-size:11px; }
  .lines code { white-space:pre; tab-size:3; font-size:12px; padding-right:10px; color:var(--ink2); }
  .lines .deletion { background:rgba(240,125,94,.1) }
  .deletion code { color:var(--bad) }
  .lines .addition { background:rgba(95,210,165,.10); }
  .addition code { color:var(--ok); }
  .tools { margin:5px 0; }
  .detail { background:rgba(var(--v-rgb),.08); padding:9px; border-radius:8px; gap:3px 14px; }
  .detail code { flex-basis:100%; }
  .detail code:first-child { color:var(--ink-v); }
  .detail span,.facts { font-size:11px; color:var(--ink2); }
  .list { margin-top:8px; max-height:230px; overflow:auto; scrollbar-width:thin; }
  .list button { width:100%; justify-content:space-between; text-align:left; min-width:0; }
  .list span { color:var(--warn); font-size:11px; }
  .list span.ok { color:var(--ok); }
  select { font:inherit; color:var(--ink); background:var(--island); border:1px solid var(--line2); border-radius:7px; padding:6px; width:100%; }
  .facts { margin-top:8px; gap:5px 12px; }
  pre { background:rgba(0,0,0,.14); padding:10px; border-radius:8px; overflow:auto; white-space:pre-wrap; overflow-wrap:anywhere; max-height:280px; }
  details { border-top:1px solid var(--line); padding-top:8px; margin-top:12px; }
  summary { cursor:pointer; color:var(--ink-v); }
  dl { display:grid; grid-template-columns:auto minmax(0,1fr); gap:5px 12px; color:var(--mute); }
  dd { margin:0; color:var(--ink2); }
  @container (width < 460px) {
    .stages { grid-template-columns:repeat(2,minmax(0,1fr)); }
    .stages button { flex-direction:row; align-items:center; justify-content:space-between; }
    .views,.tools { gap:3px; }
    button { padding:6px 7px; }
  }
</style>

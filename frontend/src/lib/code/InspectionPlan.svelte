<script lang="ts">
  import {t} from '../i18n';
  import {parserHelp,type InspectionPlan} from './inspection';
  import type {Profile} from './evidence';

  let {plan,profile,busy,begin,cancel,limited}:{
    plan:InspectionPlan;profile:Profile;busy:boolean;limited:boolean;begin:()=>void;cancel:()=>void
  }=$props();
  let consent=$state(false);
  let write=$state(false);
  function command(program:InspectionPlan['command']){
    return [program.executable,...program.args]
      .map(value=>/\s/.test(value)?JSON.stringify(value):value).join(' ');
  }
  const transfer=$derived(plan.action==='transfer');
</script>

<section data-inspection-plan={plan.action}>
  <div class="title">
    <strong>{t(plan.types && plan.action==='scan'?'parser.types_scan':`parser.${plan.action}`)}</strong>
    <small>{t('parser.files',{count:plan.files.length})}</small>
  </div>
  <p>{t(plan.types?'parser.type_scope':'parser.scope')}</p>
  {#if plan.types}
    <small>TypeScript {plan.types.compiler} · {t('parser.source_map')} · {plan.types.map_sha256.slice(0,12)}</small>
  {/if}
  {#if limited || plan.omitted.length}<small class="warn">{t('parser.limited')}</small>{/if}
  {#each plan.changes as change (change.id)}
    <article>
      <div class="title">
        <bdi>{plan.files.find(f=>f.id===change.id)?.path}</bdi>
        <small>{t('parser.line',{n:change.line})}</small>
      </div>
      {#if change.merged}<p class="warn">{t('parser.merged')}</p>{/if}
      <pre class="old">− {change.before}</pre>
      <pre class="new">+ {change.after}</pre>
      <small>{change.previous.slice(0,12)} → {change.next.slice(0,12)}</small>
    </article>
  {/each}
  {#if plan.changes.length}<p>{t('parser.controls')}</p>{/if}
  <details>
    <summary>{t('parser.domains')}</summary>
    {#each plan.configs as file}<code><bdi>{file.path}</bdi> · {file.sha256.slice(0,12)}</code>{/each}
    {#if profile.hints.length}
      <p>{t('code.hints')}</p>
      {#each profile.hints as hint}
        <small>{hint.source}</small><pre>{hint.command}</pre>
      {/each}
    {/if}
    {#each plan.files as file}<code><bdi>{file.path}</bdi> · {file.sha256.slice(0,12)}</code>{/each}
    {#if plan.omitted.length}
      <p>{t('parser.omitted')}</p>
      {#each plan.omitted as file}<code><bdi>{file}</bdi></code>{/each}
    {/if}
  </details>
  <details open>
    <summary>{t('parser.plan')}</summary>
    <small>{t('parser.available')} · <bdi>{plan.tools[0].path}</bdi></small>
    {#each plan.probes as probe}<pre>{command(probe)}</pre>{/each}
    {#if plan.setup}
      {#if plan.setup.reuse}
        <small data-inspect-reuse>{t('parser.reuse')}</small>
        <code>{plan.setup.reuse}</code>
      {:else}
        <p>{t('parser.compile',{n:plan.setup.timeout})}</p>
        <pre class="driver" data-inspect-build>{command(plan.setup.build)}</pre>
      {/if}
    {/if}
    <pre>{command(plan.command)}</pre>
    <small>{plan.phases.map(phase=>t(`parser.${phase}`)).join(' → ')} · {t('parser.phase_time',{n:plan.timeout})}</small>
    <details>
      <summary>{t('parser.sdk')}</summary>
      <div class="driver">
        {#each plan.tools as tool}
          <code><bdi>{tool.path}</bdi>{'\n'}{tool.sha256}</code>
        {/each}
      </div>
      {#if plan.types}
        <small>{t('parser.source_map')}</small><code>{plan.types.map_sha256}</code>
        {#if plan.types.after_sha256}<code>→ {plan.types.after_sha256}</code>{/if}
      {/if}
      <small>{t('project.version')}</small><code>{plan.version}</code>
      {#if plan.after}<code>→ {plan.after}</code>{/if}
    </details>
    <details>
      <summary>{t('parser.worker')}</summary>
      <p>{t(plan.types?'parser.type_help':parserHelp(plan.language))}</p>
      <small>SHA-256 · {plan.worker_sha256}</small>
      <pre class="driver">{plan.driver}</pre>
    </details>
  </details>
  <label>
    <input type="checkbox" data-inspect-consent bind:checked={consent} disabled={busy}/>
    <span>{t(plan.types?'parser.type_approve':'parser.approve')}</span>
  </label>
  {#if transfer}
    <label>
      <input type="checkbox" data-inspect-write bind:checked={write} disabled={busy}/>
      <span>{t('parser.commit')}</span>
    </label>
  {/if}
  <div class="buttons">
    <button class="bt pri" data-inspect-begin disabled={busy || !consent || (transfer && !write)} onclick={begin}>{t(plan.types && plan.action==='scan'?'parser.type_start':`parser.start_${plan.action}`)}</button>
    <button class="bt" data-inspect-decline disabled={busy} onclick={cancel}>{t('parser.decline')}</button>
  </div>
</section>

<style>
  section { color:var(--ink2); }
  .title,.buttons { display:flex; flex-wrap:wrap; gap:5px 8px; align-items:center; }
  .title { justify-content:space-between; color:var(--ink); }
  strong { font-weight:650; }
  p,details { margin:7px 0; }
  .warn { color:var(--warn); }
  small { font-size:11px; color:var(--mute); }
  article { border:1px solid var(--line); border-radius:10px; padding:8px; margin:7px 0; }
  details { padding:6px 0; border-top:1px solid var(--line); }
  summary { cursor:pointer; color:var(--ink-v); }
  code,pre { display:block; padding:4px; margin:3px 0; user-select:text; font:11px/1.5 Consolas,'Cascadia Code',monospace;
    white-space:pre-wrap; overflow-wrap:anywhere; background:rgba(0,0,0,.13); border-radius:5px; }
  .old { color:var(--bad); }
  .new { color:var(--ok); }
  .driver { overflow:auto; max-height:180px; }
  label { display:flex; align-items:flex-start; gap:8px; margin:8px 0; cursor:pointer; font-size:12px; }
  input { flex:none; width:15px; height:15px; margin:2px 0; accent-color:var(--v); }
  button { padding:7px 10px; font-size:12px; }
</style>

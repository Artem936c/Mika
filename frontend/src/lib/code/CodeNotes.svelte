<script lang="ts">
  import {t} from '../i18n';
  import type { ContractPlan, ContractReport, ReviewSheet } from './contract';
  let {notes, plan, proof}: {
    notes:ReviewSheet; plan?:ContractPlan; proof?:ContractReport;
  }=$props();
</script>

<div class="annotations" data-code-notes>
  {#if !proof}<p>{t('contract.read_only')}</p>{/if}
  {#each notes.notes as note}
    {@const bug=note.finding==='boundary' || note.finding==='repeat'}
    <article class:bug>
      <div class="anchor">
        <strong>{t(bug?'contract.issue':note.finding==='style'?'contract.style':'contract.guide')}</strong>
        <bdi>{note.path} · {note.first}{note.last!==note.first?'–'+note.last:''}</bdi>
        <small title={note.sha256}>{note.sha256.slice(0,9)}</small>
      </div>
      <pre>{note.line.trim()}</pre>
      <p>{t(`contract.note_${note.finding}`)}</p>
      {#if note.sample}
        <code>{note.sample.events}</code>
        <small>{t('code.expected')} {note.sample.expected} · {t(proof?.checks.some(c=>c.accepted && c.kind==='regression_before')?'code.actual':'contract.predicted')} {note.observed}</small>
      {/if}
    </article>
  {/each}
  {#if plan}
    <details>
      <summary>{t('contract.api')}</summary>
      <p>{t('contract.calls')}</p>
      {#each plan.signatures as signature}<code>{signature}</code>{/each}
      <small>tests/client.rs · SHA-256 · {plan.consumer_sha256}</small>
    </details>
    <details>
      <summary>{t('contract.test')} · tests/contract.rs</summary>
      <pre>{plan.regression_test}</pre>
    </details>
    <details>
      <summary>{t('contract.guide')} · README.md</summary>
      <pre>{plan.instructions}</pre>
    </details>
    {#if proof}
      <h5>{t('contract.checks')}</h5>
      {#each plan.steps as step,i}
        {@const result=proof.checks[i]}
        <div class="probe">
          <p>{t(`contract.${step.kind}`)}</p>
          <small title={step.version}>{step.version.slice(0,9)}</small>
          {#if result && result.version===step.version && result.kind===step.kind}
            <span class:accepted={result.accepted}>
              {t(result.accepted ? (result.kind==='regression_before'?'contract.failed_once':'contract.passed'):'contract.failed')}
            </span>
          {:else}
            <span>{t('contract.waiting')}</span>
          {/if}
        </div>
      {/each}
    {/if}
  {/if}
</div>

<style>
  .annotations {font-size:12px; line-height:1.5; overflow-wrap:anywhere; min-width:0}
  p,h5,pre {margin:0}
  p {color:var(--ink2)}
  article {background:rgba(var(--v-rgb),.07); border-radius:10px; padding:9px 11px; margin-top:7px}
  article.bug {background:rgba(225,139,100,.07)}
  .anchor,.probe {display:flex; align-items:center; flex-wrap:wrap; gap:5px 12px}
  .anchor strong {color:var(--ink-v)}
  .bug strong,.probe span {color:var(--warn)}
  small {color:var(--mute); font-size:11px}
  .anchor small {margin-left:auto}
  pre,code {font:12px/1.5 ui-monospace,Consolas,monospace; user-select:text; white-space:pre-wrap; overflow-wrap:anywhere}
  code {display:block; margin-top:5px}
  pre {background:rgba(0,0,0,.14); padding:6px 8px; border-radius:7px; margin:6px 0; max-height:220px; overflow:auto}
  details,.probe {border-top:1px solid var(--line); padding:8px 0 3px}
  details:first-of-type {margin-top:9px}
  summary {cursor:pointer; color:var(--ink-v)}
  summary+p {margin-top:5px}
  h5 {margin:12px 0 5px; font-size:12px}
  .probe p {flex:1; min-width:125px}
  .probe .accepted {color:var(--ok)}
</style>

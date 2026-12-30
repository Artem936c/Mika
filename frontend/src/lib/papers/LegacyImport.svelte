<script lang="ts">
  import Icon from '../Icon.svelte';
  import SaveCopy from './SaveCopy.svelte';
  import {w} from './paper';
  import type {Session} from './session.svelte';
  import {grouped,importTarget,type Capabilities,type ImportPreview,type Check} from './legacy';

  let {s,indices}:{s:Session;indices:number[]}=$props();
  let selected=$state<number>();
  const file=$derived(selected??indices[0]);
  const name=$derived(s.view?.files[file]?.name??'');
  const target=$derived(importTarget(name));
  let status=$state<Capabilities>();
  let draft=$state<ImportPreview>();
  let working=$state(false);
  async function select(next:number){
    if(s.busy||file===next)return;
    if(draft&&!await s.discard())return;
    s.error='';
    draft=undefined;
    status=undefined;
    selected=next
  }
  async function probe(){
    status=await s.run<Capabilities>('legacy_status',{file})
  }
  async function convert(pdf:boolean){
    if(!status?.available||status.modern!==target||pdf&&!status.pdf||s.busy)return;
    working=true;
    draft=undefined;
    const result=await s.run<ImportPreview>('legacy_copy',{file,pdf});
    working=false;
    if(!result)return;
    if(result.report.extension!==(pdf?'pdf':target)||!result.report.checks.length){
      await s.discard();
      s.error='import_check';
      return
    }
    draft=result
  }
</script>

{#snippet item(check:Check)}
 <li data-legacy-check={check.kind} data-state={check.status}>
   <div>
     <span>{w('legacy.aspect.'+check.kind)}</span>
     {#if check.at}
       {#if check.kind==='layout'||check.kind==='overflow'||check.kind==='fonts'}<small>{w('legacy.page',{page:check.at})}</small>
       {:else}<code>{check.at}</code>{/if}
     {/if}
   </div>
   {#if check.sample}
     <div class="legacy-sample"><small>{w('legacy.first')}</small>
       <b>{check.sample[0]||'—'} <span>→</span> {check.sample[1]||'—'}</b>
     </div>
   {:else if check.before!==null||check.after!==null}
     <b>{check.before??'—'} <span>→</span> {check.after??'—'}</b>
   {/if}
 </li>
{/snippet}

<section class="import-editor legacy" data-legacy>
  <div class="import-controls">
    <label>{w('file')}
      <select disabled={s.busy} data-legacy-file value={String(file)} onchange={e=>select(Number(e.currentTarget.value))}>
        {#each indices as i}
          <option value={String(i)}>{i+1} · {s.view?.files[i]?.name}</option>
        {/each}
      </select>
    </label>
    {#if target&&!status}
      <button disabled={s.busy} class="paper-primary" data-legacy-probe onclick={probe}>{w('legacy.probe')}</button>
    {/if}
  </div>
  {#if !target}
    <p class="paper-alert" data-legacy-blocked role="alert">{w('err.import_macro')}</p>
  {:else if !status}
    <p>{w(target==='xlsx'?'legacy.book':'legacy.office')}</p>
    <small>{w('legacy.boundary')}</small>
  {:else if !status.available}
    <div data-legacy-unavailable role="status">
      <h3>{w('legacy.missing')}</h3>
      <p>{w(status.native_sheet?'legacy.missingSheet':'legacy.missingOffice')}</p>
    </div>
    <button data-legacy-probe disabled={s.busy} onclick={probe}>{w('legacy.retry')}</button>
  {:else if !draft}
    <div class="legacy-ready" data-legacy-ready>
      <Icon name="lock-keyhole" size={17}/>
      <div><strong>{status.source.toUpperCase()} → {status.modern.toUpperCase()}{status.pdf?' / PDF':''}</strong>
        <small>{w(status.native_sheet?'legacy.sheetReader':'legacy.officeReader')}</small>
      </div>
    </div>
    <p>{w(status.native_sheet?'legacy.book':'legacy.office')}</p>
    {#if status.pdf}<small>{w('legacy.static')}</small>{/if}
    {#if working}
      <p role="status">{w('legacy.working')}</p>
    {:else}
      <div class="legacy-actions">
        <button data-legacy-modern class="paper-primary" disabled={s.busy} onclick={()=>convert(false)}>
          {w('legacy.prepare',{format:status.modern.toUpperCase()})}
        </button>
        {#if status.pdf}<button data-legacy-pdf disabled={s.busy} onclick={()=>convert(true)}>{w('legacy.prepare',{format:'PDF'})}</button>{/if}
      </div>
    {/if}
  {:else}
    {@const report=draft.report}
    {@const groups=grouped(report)}
    <div class="legacy-heading" data-legacy-report={groups.summary} role="status">
      <div><small>{status.source.toUpperCase()} → {report.extension.toUpperCase()}</small>
        <h2>{w('legacy.'+groups.summary)}</h2>
      </div>
      <button data-legacy-again disabled={s.busy} onclick={async()=>{if(await s.discard())draft=undefined}}>{w('legacy.again')}</button>
    </div>
    <p>{w(report.extension==='pdf'?'legacy.static':status.native_sheet?'legacy.sheetCaution':'legacy.officeCaution')}</p>
    {#if report.preview}
      <figure data-legacy-pair>
        <figcaption>{w('legacy.page',{page:report.preview.page})}</figcaption>
        <div>
          {#each ['original','copy'] as which}
            {@const label=w('legacy.'+which)}
            <span><small>{label}</small><img alt={label} src={'data:image/png;base64,'+(which==='original'?report.preview.original:report.preview.copy)}/></span>
          {/each}
        </div>
      </figure>
    {/if}
    <small>{w('legacy.legend')}</small>
    {#if groups.different.length}
      <div>
        <h3 class="paper-alert">{w('legacy.differences')} · {groups.different.length}</h3>
        <ul>{#each groups.different as check}{@render item(check)}{/each}</ul>
      </div>
    {/if}
    {#if groups.unverified.length}
      <div>
        <h3>{w('legacy.unknown')} · {groups.unverified.length}</h3>
        <ul>{#each groups.unverified as check}{@render item(check)}{/each}</ul>
      </div>
    {/if}
    {#if groups.match.length}
      <details data-legacy-matches>
        <summary>{w('legacy.matches')} · {groups.match.length}</summary>
        <ul>{#each groups.match as check}{@render item(check)}{/each}</ul>
      </details>
    {/if}
    {#key draft.ticket}
      <SaveCopy {s} ticket={draft.ticket} label={w('legacy.save',{format:report.extension.toUpperCase()})} savedLabel={w('legacy.saved')}/>
    {/key}
  {/if}
</section>

<style>
 .legacy-ready,.legacy-heading,.legacy-actions,.legacy li{display:flex;align-items:center;gap:11px}
 .legacy-heading,.legacy-actions{flex-wrap:wrap}
 .legacy-ready{background:var(--glow);border-radius:12px;padding:13px 15px}
 .legacy-ready small,.legacy li :is(small,code){display:block;margin-top:3px}
 .legacy-heading,.legacy li{justify-content:space-between}
 .legacy li{padding:8px 0;border-top:1px solid var(--line);font-size:14px}
 .legacy ul{list-style:none;padding:0;margin:7px 0 0}
 .legacy li b{font-variant-numeric:tabular-nums;white-space:nowrap;font-size:13px}
 .legacy .legacy-sample{text-align:end;max-width:62%}
 .legacy .legacy-sample b{white-space:normal;overflow-wrap:anywhere}
 .legacy li b span{color:var(--sub);font-weight:500}
 .legacy summary{color:var(--accent);font-size:14px;font-weight:670}
 .legacy figure{margin:0}
 .legacy figcaption{font-weight:650;margin-bottom:6px}
 .legacy figure div{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:10px}
 .legacy figure span{display:grid;gap:6px;align-content:start;text-align:center}
 .legacy figure img{max-width:100%;max-height:250px;margin:auto;background:white;border:1px solid var(--line);border-radius:5px}
</style>

<script lang="ts">
 import DocumentBundle from './DocumentBundle.svelte';
 import {dateLocale} from '../i18n';
 import Icon from '../Icon.svelte';
 import {w,monthLabel,rubles} from './paper';
 import type {Session} from './session.svelte';
 let {s}:{s:Session}=$props();
 const files=$derived(s.view?.files??[]);
 const result=$derived(s.result);
 const year=$derived(s.month.split('-')[0]);
 const month=$derived(s.month.split('-')[1]);
 function changePeriod(y:string,m:string){
   s.quote=null;
   s.error='';
   s.month=y+'-'+m;
 }
</script>

{#if s.bundle&&result?.totals}
 <DocumentBundle {s} bundle={s.bundle} review={result}/>
{:else}
<form class="paper-form" onsubmit={e=>{e.preventDefault();void s.check()}}>
  <label>{w('template')}
    <select data-paper-template disabled={s.busy} bind:value={s.template} onchange={()=>{s.quote=null;s.error=''}}>
      <option value={-1} disabled>{w('select')}</option>
      {#each files as file,i}
        <option value={i}>{i+1} · {file.name}</option>
      {/each}
    </select>
  </label>
  <div class="paper-period">
    <label>{w('monthName')}
      <select data-paper-month disabled={s.busy||!!s.command} value={month} onchange={e=>changePeriod(year,e.currentTarget.value)}>
        {#each Array(12) as _,i}
          <option value={String(i+1).padStart(2,'0')}>{new Date(2000,i,1).toLocaleString(dateLocale(),{month:'long'})}</option>
        {/each}
      </select>
    </label>
    <label>{w('year')}
      <input data-paper-year disabled={s.busy||!!s.command} type="number" min="1900" max="9999" required value={year} oninput={e=>changePeriod(e.currentTarget.value,month)}/>
    </label>
  </div>
  <button class="paper-primary" data-paper-check disabled={s.busy||year.length!==4||Number(year)<1900||s.template<0||!!result}>{w('check')}</button>
</form>
{#if !result}
  <p>{w('reportIntro')}</p>
  <details class="paper-help">
    <summary>{w('help')}</summary>
    <p>{w('required')}</p>
  </details>
{:else}
  <div class="paper-ledger">
    <h2>{w('periodTitle',{month:monthLabel(result.period)})}</h2>
    {#if result.issues.length}
      <div class="paper-warn">
        <h3><Icon name="alert"/>{w('need')}</h3>
        {#each result.issues as issue}
          {@const old=result.rows.find(r=>r.file===issue.file)}
          <div data-paper-issue={issue.reason}>
            <span>
              <b>{files[issue.file]?.name} {issue.at?' · '+issue.at:''}</b>
              {issue.reason==='period'&&old?w('conflict',{date:old.date,month:monthLabel(result.period)}):w('err.'+issue.reason)}
            </span>
            <button disabled={s.busy} data-paper-replace={issue.file} onclick={()=>s.swap(issue.file)}>
              <Icon name="refresh-cw" size={14}/>{w('replace')}
            </button>
          </div>
        {/each}
      </div>
    {/if}
    {#if result.rows.length}
      <p>{w('fieldHint')}</p>
      <table>
        <thead><tr><th>{w('region')}</th><th>{w('date')}</th><th>{w('amount')}</th></tr></thead>
        <tbody>
          {#each result.rows as row}
            {@const bad=result.issues.some(i=>i.file===row.file&&i.reason==='period')}
            <tr>
              <th scope="row"><span>{row.file+1}</span>{row.region}
                {#if result.totals}
                  <button class="paper-swap" disabled={s.busy} data-paper-update={row.file} title={w('replace')+' · '+row.source}
                    aria-label={w('replace')+' · '+row.source} onclick={()=>s.swap(row.file)}><Icon name="refresh-cw" size={13}/></button>
                {/if}
              </th>
              <td>
                <button disabled={s.busy} class:paper-outside={bad} data-paper-date={row.file}
                  title={row.source+' · B4'} onclick={()=>s.open(row.file,'B4')}>{row.date}</button>
              </td>
              <td>
                <button disabled={s.busy} data-paper-price={row.file}
                  title={row.source+' · C4'} onclick={()=>s.open(row.file,'C4')}>{rubles(row.kopecks)}</button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
    {#if result.totals}
      <div class="paper-counts">
        <div>
          <small>{w('total')}</small>
          <strong data-paper-total>{rubles(result.totals.kopecks)}</strong>
          <code>{result.totals.at} = {result.totals.formula}</code>
        </div>
        <div>
          <small>{w('delta',{a:result.rows[0].region,b:result.rows[1].region})}</small>
          <strong data-paper-delta>{rubles(result.totals.delta)}</strong>
          <code>C3 − C4</code>
        </div>
      </div>
      {#each s.view?.replaced??[] as previous}
        <p>{previous.region} · {w('removed',{date:previous.date,amount:rubles(previous.kopecks)})}</p>
      {/each}
      <div class="bundle-intro">
        <h3>{w('bundleTitle')} · XLSX, DOCX, PPTX, PDF</h3>
        <p>{w('bundleStyle')}</p>
        <div>
          <button class="paper-primary" data-bundle-build disabled={s.busy} onclick={()=>s.stageBundle(false)}>
            <Icon name="folder" size={16}/>{w('bundle')}
          </button>
          {#if !s.command}<button data-bundle-templates disabled={s.busy} onclick={()=>s.stageBundle(true)}>{w('bundleTemplate')}</button>{/if}
        </div>
      </div>
      {#if !s.command}
      {#if s.saved}
        <div role="status" class="paper-success" data-paper-saved>
          <Icon name="circle-check" size={19}/><span>{s.saved.name} · {w('saved')}</span>
        </div>
      {:else}
        <div class="paper-bottom">
          <small>{w('saveHint')}</small>
          <button data-paper-save disabled={s.busy} onclick={()=>s.save()}><Icon name="file-spreadsheet"/>{w('saving')}</button>
        </div>
      {/if}
      {/if}
    {/if}
  </div>
{/if}
{/if}

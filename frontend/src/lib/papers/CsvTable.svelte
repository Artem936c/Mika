<script lang="ts">
 import {w,rubles} from './paper';
 import {lines,type Table} from './imports';
 let {sheet,preview=false}:{sheet:Table['sheet'];preview?:boolean}=$props();
 let issues=$state(false);
 let page=$state(0);
 const size=12;
 const rows=$derived(issues?sheet.rows.filter(r=>r.issues.length):sheet.rows);
 const pages=$derived(Math.ceil(rows.length/size));
 const schema=$derived(sheet.schema);
 const blocked=$derived(sheet.rows.some(r=>r.issues.length));
</script>
{#if !preview}
  <div class="import-summary">
    <div>
      <h3>{w('csvStats',{kept:sheet.rows.filter(r=>!r.excluded).length,rows:sheet.rows.length})}</h3>
      <small class:paper-alert={blocked}>{w(blocked?'needsFix':'sheetOk')}</small>
    </div>
    {#if sheet.total!==null}
      <div><small>{w('total')}</small><strong data-csv-total>{rubles(sheet.total)}</strong></div>
    {:else if blocked}
      <button aria-pressed={issues} onclick={()=>{issues=!issues;page=0}}>{w('problems')}</button>
    {/if}
  </div>
{:else}<small>{w('sample')}</small>{/if}
<div class="import-scroll" data-csv-table>
  <table>
    <thead><tr>
      <th>{w('lines')}</th>
      {#each sheet.headers as h,i}
        <th>{h}
          {#if !preview}
            {@const type=i===schema.date?w('dateField'):i===schema.amount?w('moneyField'):i===schema.key?w('idField'):w('asText')}
            {#if type!==h}<small>{type}</small>{/if}
          {/if}
        </th>
      {/each}
      {#if !preview}<th>{w('status')}</th>{/if}
    </tr></thead>
    <tbody>
     {#each rows.slice(page*size,(page+1)*size) as r}
       <tr class:import-problem={r.issues.length>0} class:import-omit={r.excluded}>
        <th scope="row">{lines(r)}</th>
        {#each r.raw as v,i}
          {@const typed=i===schema.date?r.date:i===schema.amount&&r.kopecks!==null?rubles(r.kopecks):null}
          <td>
            {#if typed!==null}
              <small>{v}</small><b>{typed}</b>
            {:else}
              {v}
              {#if r.active.includes(i)}<small>{w('literal')}</small>{/if}
            {/if}
          </td>
        {/each}
        {#if !preview}
          <td>
            {#each r.issues as issue}<span class="paper-alert" data-csv-issue={issue}>{w('csvIssue.'+issue)}</span>{/each}
            {#if r.duplicate!==null}
              <small>{w(r.excluded?'omit':'similar',{line:r.duplicate})}</small>
            {/if}
            {#if r.rounded}<small>{w('rounded')}</small>{/if}
            {#if !r.rounded&&!r.issues.length&&r.duplicate===null}<span class="paper-success">{w('accepted')}</span>{/if}
          </td>
        {/if}
       </tr>
     {/each}
    </tbody>
  </table>
</div>
{#if pages>1}
  <div class="paper-bottom">
    <button disabled={!page} onclick={()=>page--}>{w('previous')}</button>
    <small>{page+1} / {pages}</small>
    <button disabled={page>=pages-1} onclick={()=>page++}>{w('next')}</button>
  </div>
{/if}

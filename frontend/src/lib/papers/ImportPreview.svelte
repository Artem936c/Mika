<script lang="ts">
 import type {Session} from './session.svelte';
 import {w} from './paper';
 import {emptySchema,type Charset,type Delimiter,type Table,type Guess} from './imports';
 import CsvTable from './CsvTable.svelte';
 import SaveCopy from './SaveCopy.svelte';
 let {s,indices}:{s:Session;indices:number[]}=$props();
 let slot=$state(0);
 const file=$derived(indices[slot]);
 let guess=$state.raw<Guess>();
 let charset=$state<Charset>('utf8');
 let delimiter=$state<Delimiter>('comma');
 let schema=$state(emptySchema());
 let sample=$state.raw<Table>();
 let result=$state.raw<Table>();
 const fields=[['key','idField','id'],['date','dateField','date'],['amount','moneyField','amount']] as const;
 function reset(){
   sample=guess=undefined;s.error='';schema=emptySchema()
 }
 async function read(){
   reset();
   guess=await s.run<Guess>('csv_guess',{file});
   if(!guess)return;
   charset=guess.encoding.charset;
   delimiter=guess.options[0];
   await preview();
 }
 async function preview(){
   sample=undefined;schema=emptySchema();
   sample=await s.run<Table>('csv_sample',{file,dialect:{charset,delimiter}})
 }
 async function check(){
   result=await s.run<Table>('csv_review',{file,dialect:{charset,delimiter},schema:$state.snapshot(schema)})
 }
 async function revise(){
   if(await s.run('discard'))result=undefined
 }
</script>
<div class="import-editor">
 {#if result}
    <div class="import-title">
      <h3>{s.view?.files[file].name}</h3>
      <small>{w('charset.'+charset)} · {w('delim.'+delimiter)}</small>
    </div>
    <div class="import-recap">
      <span>{w('handle.'+schema.duplicates)}</span>
      {#if schema.amount!==null}
        <span>{w('units.'+schema.unit)}</span>
        <span>{w('rounding')} · {w('round.'+schema.rounding)}</span>
      {/if}
    </div>
    <CsvTable sheet={result.sheet}/>
    <div class="paper-bottom">
      <button data-csv-again disabled={s.busy} onclick={revise}>{w('editAgain')}</button>
      {#if result.ticket!==null}
        <SaveCopy {s} ticket={result.ticket} label={w('export')}/>
      {/if}
    </div>
 {:else}
    <div class="import-controls">
      <label>{w('file')}
        <select disabled={s.busy} bind:value={slot} onchange={reset}>
          {#each indices as i,n}<option value={n}>{i+1} · {s.view?.files[i].name}</option>{/each}
        </select>
      </label>
      {#if guess}
        <label>{w('encoding')}
          <select disabled={s.busy||guess.encoding.options.length===1} value={charset}
            onchange={e=>{charset=e.currentTarget.value as Charset;void preview()}}>
            {#each guess.encoding.options as id}<option value={id}>{w('charset.'+id)}</option>{/each}
          </select>
        </label>
        <label>{w('separator')}
          <select disabled={s.busy||guess.options.length===1} value={delimiter}
            onchange={e=>{delimiter=e.currentTarget.value as Delimiter;void preview()}}>
            {#each guess.options as id}<option value={id}>{w('delim.'+id)}</option>{/each}
          </select>
        </label>
      {:else}
        <button class="paper-primary" data-csv-read disabled={s.busy} onclick={read}>{w('load')}</button>
      {/if}
    </div>
    {#if guess}
      {#if guess.encoding.options.length>1}<small class="paper-alert">{w('chooseCharset')}</small>{/if}
      {#if guess.options.length>1}<small class="paper-alert">{w('chooseDelimiter')}</small>{/if}
    {:else}<p>{w('readHint')}</p>{/if}
    {#if sample}
      <CsvTable sheet={sample.sheet} preview/>
      <p>{w('csvIntro')}</p>
      <div class="import-fields">
        {#each fields as [key,label,attr]}
          <label>{w(label)}
            <select {...{['data-csv-'+attr]:''}} disabled={s.busy} value={String(schema[key]??-1)}
              onchange={e=>{const n=Number(e.currentTarget.value);schema[key]=n<0?null:n}}>
              <option value="-1">{w('none')}</option>
              {#each sample.sheet.headers as h,k}
                <option value={String(k)} disabled={fields.some(([other])=>key!==other&&schema[other]===k)}>{k+1} · {h}</option>
              {/each}
            </select>
          </label>
        {/each}
        <label>{w('duplicates')}
          <select data-csv-duplicates bind:value={schema.duplicates} disabled={s.busy}>
            {#each ['review','keep','drop_identical'] as id}<option value={id}>{w('handle.'+id)}</option>{/each}
          </select>
        </label>
        {#if schema.amount!==null}
          <label>{w('unit')}
            <select bind:value={schema.unit} disabled={s.busy}>
              {#each ['rubles','thousands'] as id}<option value={id}>{w('units.'+id)}</option>{/each}
            </select>
          </label>
          <label>{w('rounding')}
            <select bind:value={schema.rounding} disabled={s.busy}>
              {#each ['exact','nearest','truncate'] as id}<option value={id}>{w('round.'+id)}</option>{/each}
            </select>
          </label>
        {/if}
      </div>
      <small>{w('csvHelp')}</small>
      <button class="paper-primary" data-csv-check disabled={s.busy} onclick={check}>{w('csvCheck')}</button>
    {/if}
 {/if}
</div>

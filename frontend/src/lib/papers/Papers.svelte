<script lang="ts">
 import {onMount} from 'svelte';
 import Icon from '../Icon.svelte';
 import {t} from '../i18n';
 import {w} from './paper';
 import {papers as s} from './session.svelte';
 import Recovery from './Recovery.svelte';
 import MonthlyCommands from './MonthlyCommands.svelte';
 import WorkbookPreview from './WorkbookPreview.svelte';
 import DocumentSource from './DocumentSource.svelte';
 import ImportPreview from './ImportPreview.svelte';
 import LegacyImport from './LegacyImport.svelte';
 import OpenEditor from './OpenEditor.svelte';
 import DocumentDiff from './DocumentDiff.svelte';
 import {eligible} from './versions';
 import WordEditor from './WordEditor.svelte';
 import TextEdit from './TextEdit.svelte';
 import ScanReview from './ScanReview.svelte';
 import PdfPages from './PdfPages.svelte';
 import RedactionReview from './RedactionReview.svelte';
 import './papers.css';
 import './import.css';

 let {commands}:{commands?:()=>void}=$props();
 let openEditor=$state(false);
 const files=$derived(s.view?.files??[]);
 const legacy=$derived(files.flatMap((f,i)=>f.kind==='needs_import'?[i]:[]));
 const csv=$derived(files.flatMap((f,i)=>/\.csv$/i.test(f.name)?[i]:[]));
 const pdfs=$derived(files.flatMap((f,i)=>f.kind==='pdf'?[i]:[]));
 const scans=$derived(files.flatMap((f,i)=>['pdf','image'].includes(f.kind)?[i]:[]));
 const texts=$derived(files.flatMap((f,i)=>/\.(txt|md|markdown)$/i.test(f.name)?[i]:[]));
 const compare=$derived(eligible(files));
 const writing=$derived(files.flatMap((f,i)=>/\.(txt|md|markdown|docx)$/i.test(f.name)?[i]:[]));
 const sheets=$derived(files.every(f=>f.kind==='xlsx')&&files.length>=3);
 onMount(()=>{
   s.enter();
   return ()=>s.leave()
 });
</script>

<div data-papers>
 {#if openEditor&&!s.view}
  <OpenEditor done={()=>openEditor=false}/>
 {:else if !s.view}
  <Recovery disabled={s.busy}/>
  <div class="paper-start">
    <div class="paper-safety"><Icon name="lock-keyhole" size={14}/>{t('review.local')}</div>
    <h2>{w('intro')}</h2>
    <p>{w('desc')}</p>
    <button class="paper-primary" data-paper-begin disabled={s.busy} onclick={()=>s.begin()}><Icon name="folder" size={18}/>{s.busy?t('review.busy'):w('begin')}</button>
    <button data-editor-begin disabled={s.busy} onclick={()=>{s.error='';openEditor=true}}><Icon name="pencil" size={17}/>{w('editor.title')}</button>
    {#if commands}<MonthlyCommands {s} {commands}/>{/if}
    {#if s.busy}<button onclick={()=>s.end()}>{t('review.stop')}</button>{/if}
    <div class="paper-options">
      <div><Icon name="search" size={21}/><h3>{w('find')}</h3><p>{w('findIntro')}</p></div>
      <div><Icon name="file-spreadsheet" size={21}/><h3>{w('report')}</h3><p>{w('reportIntro')}</p></div>
      <div><Icon name="file-text" size={21}/><h3>{w('formats')}</h3><p>{w('formatsIntro')} {w('compare.intro')} {w('legacy.intro')}</p></div>
      <div><Icon name="scan-eye" size={21}/><h3>{w('scan.title')}</h3><p>{w('scan.intro')}</p></div>
    </div>
  </div>
 {:else}
  <div class="paper-bar">
    <div class="paper-tabs">
      {#if !s.command}<button data-paper-find aria-pressed={s.tab==='find'} disabled={s.busy} onclick={()=>s.switchTab('find')}><Icon name="search"/>{w('find')}</button>{/if}
      {#if compare.length}
        <button data-paper-compare aria-pressed={s.tab==='compare'} disabled={s.busy} onclick={()=>s.switchTab('compare')}><Icon name="copy"/>{w('compare.title')}</button>
      {/if}
      {#if legacy.length}
        <button data-paper-legacy aria-pressed={s.tab==='legacy'} disabled={s.busy} onclick={()=>s.switchTab('legacy')}><Icon name="copy"/>{w('legacy.title')}</button>
      {/if}
      {#if csv.length}
        <button data-paper-csv aria-pressed={s.tab==='csv'} disabled={s.busy} onclick={()=>s.switchTab('csv')}><Icon name="file-spreadsheet"/>{w('csv')}</button>
      {/if}
      {#if texts.length}
        <button data-paper-text aria-pressed={s.tab==='text'} disabled={s.busy} onclick={()=>s.switchTab('text')}><Icon name="file-text"/>{w('text')}</button>
      {/if}
      {#if writing.length}
        <button data-paper-word aria-pressed={s.tab==='word'} disabled={s.busy} onclick={()=>s.switchTab('word')}><Icon name="pencil"/>{w('word')}</button>
      {/if}
      {#if scans.length}
        <button data-paper-scan aria-pressed={s.tab==='scan'} disabled={s.busy} onclick={()=>s.switchTab('scan')}><Icon name="scan-eye"/>{w('scan.title')}</button>
      {/if}
      {#if pdfs.length}
        <button data-paper-pdf aria-pressed={s.tab==='pdf'} disabled={s.busy} onclick={()=>s.switchTab('pdf')}><Icon name="copy"/>{w('pdf.title')}</button>
        <button data-paper-redact aria-pressed={s.tab==='redact'} disabled={s.busy} onclick={()=>s.switchTab('redact')}><Icon name="lock-keyhole"/>{w('redact.title')}</button>
      {/if}
      {#if sheets||!writing.length&&!csv.length&&!scans.length&&!legacy.length}<button data-paper-sheet aria-pressed={s.tab==='sheet'} disabled={s.busy} onclick={()=>s.switchTab('sheet')}><Icon name="file-spreadsheet"/>{w('report')}</button>{/if}
    </div>
    <button class="paper-end" data-paper-end onclick={()=>s.end(true)}><Icon name={s.busy?'stop':'x'}/>{s.busy?t('review.stop'):w('end')}</button>
  </div>
  {#if s.command}
    {@const step=s.receipt?'present':s.bundle?'save':s.result?.issues.length?'ask':s.result?'report':'check'}
    <div class="paper-command" data-paper-command>
      <b>{s.command.name} · v{s.command.version.revision}</b>
      <span data-paper-stage={step}>{s.command.path[step]} · {w('flow.'+step)}</span>
    </div>
  {/if}
  {#if s.tab==='sheet'&&s.result}<small class="paper-limit">{w('flowInactive')}</small>{/if}
  <div class="paper-grid" class:isolated={s.tab==='redact'} class:visual={s.tab==='scan'||s.tab==='pdf'}>
    <div class="paper-panel">
      {#if s.tab==='find'}
        <form class="paper-find" onsubmit={e=>{e.preventDefault();void s.search()}}>
          <input type="search" data-paper-query aria-label={w('query')} maxlength="128" bind:value={s.query} disabled={s.busy}
            oninput={()=>s.clearSearch()} placeholder={w('query')}/>
          <button class="paper-primary" disabled={s.busy||!s.query.trim()}>{w('lookup')}</button>
        </form>
        {#if s.matches}
          <div class="paper-list">
            {#each s.matches.items as hit}
              <button data-paper-hit disabled={s.busy} aria-pressed={hit.file===s.quote?.file&&hit.piece===s.quote?.piece}
                onclick={()=>s.open(hit.file,hit.piece)}>
                <span>{hit.file+1} · {files[hit.file].name}</span><b>{hit.locator}</b><Icon name="chevron-right" size={14}/>
              </button>
            {:else}<p>{w('noMatch')}</p>{/each}
            {#if s.matches.more}<p>{w('more')}</p>{/if}
            {#each s.matches.unavailable as [file,reason]}
              <p class="paper-alert">{files[file].name} · {w(reason)}</p>
            {/each}
          </div>
        {:else}<p>{w('prompt')}</p>{/if}
      {:else if s.tab==='compare'}
        <DocumentDiff {s} indices={compare}/>
      {:else if s.tab==='legacy'}
        <LegacyImport {s} indices={legacy}/>
      {:else if s.tab==='csv'}
        <ImportPreview {s} indices={csv}/>
      {:else if s.tab==='text'}
        <TextEdit {s} indices={texts}/>
      {:else if s.tab==='word'}
        <WordEditor {s} indices={writing}/>
      {:else if s.tab==='scan'}
        <ScanReview {s} indices={scans}/>
      {:else if s.tab==='pdf'}
        <PdfPages {s} indices={pdfs}/>
      {:else if s.tab==='redact'}
        <RedactionReview {s} indices={pdfs}/>
      {:else if sheets&&s.result?.totals&&!s.fresh}
        <p role="status">{w('rechecking')}</p>
      {:else if sheets}
        <WorkbookPreview {s}/>
        {#if commands&&s.fresh&&s.result?.totals&&!s.command}
          <MonthlyCommands {s} {commands} period={s.result.period}/>
        {/if}
      {:else}
        <p>{w('missing')}</p>
        <button onclick={()=>s.end(false)}>{w('recheck')}</button>
      {/if}
      {#if s.error&&s.bundle&&s.error!=='bundle_conflict'}<p class="paper-alert" role="alert">{w('err.'+s.error)}</p>{/if}
      {#if s.busy}<p role="status">{w('busy')}</p>{/if}
      {#if s.quote}<DocumentSource {s} quote={s.quote}/>{/if}
    </div>
    {#if s.tab!=='redact'}
    <section class="paper-files">
      <div class="paper-files-title"><h3>{w('sources')} · {files.length}</h3><Icon name="lock-keyhole" size={15}/></div>
      {#each files as file,i}
        {@const summary=file.skips.length?file.parts.some(v=>v.units)?t('review.partial'):t('review.skipped'):t('review.ok')}
        <details data-paper-file={i} class:paper-current={s.quote?.file===i}>
          <summary>
            <i>{i+1}</i>
            <span><b>{file.name}</b>
              <small>{s.result?.template===i?w('template'):file.kind==='needs_import'?w('legacy.title'):summary} · {file.kind==='needs_import'?file.name.split('.').at(-1)?.toUpperCase():file.kind.toUpperCase()}</small>
            </span>
            <Icon name="chevron-down" size={14}/>
          </summary>
          <div>
            {#if file.version}<code>{t('review.version',{version:file.version})}</code>{/if}
            {#each file.skips as code}<small class="paper-alert">{w(code)}</small>{/each}
            {#each file.parts as part}<small>{part.label} · {part.skipped?w(part.skipped):t('review.pieces',{n:part.units})}</small>{/each}
          </div>
        </details>
      {/each}
    </section>
    {/if}
  </div>
 {/if}
 {#if s.error&&!s.bundle&&s.tab!=='redact'}<p class="paper-alert" role="alert">{w('err.'+s.error)}</p>{/if}
</div>

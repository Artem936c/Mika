<script lang="ts">
 import {onMount} from 'svelte';
 import Icon from '../Icon.svelte';
 import {w} from './paper';
 import {EditorSession,facts,type Candidate,type Snapshot} from './editor.svelte';

 let {done}:{done:()=>void}=$props();
 const s=new EditorSession();
 const v=$derived(s.snapshot);
 let after=$state('');
 let editing=$state(false);
 const label=(key:string,params?:Record<string,string|number>)=>w('editor.'+key,params);
 function origin(item:Candidate){
   return (item.slot+1)+' · '+label(item.app)+(item.release?' · '+item.release:'')
 }
 function position(place:Snapshot['place']){
   switch(place.kind){
     case 'cell':return label('cell',{row:place.row,column:place.column});
     case 'shape':return label('shape',{slide:place.slide,shape:place.shape});
     case 'line':return w('compare.line',{n:place.line});
     case 'paragraph':return w('compare.paragraph',{n:place.paragraph})
   }
 }
 function exit(){
   after='';
   void s.close();
   done()
 }
 async function preview(shorten=false){
   if(shorten)await s.step({kind:'shorten'});
   else await s.preview(after);
   if(s.snapshot?.stage!=='ready'&&!s.error)editing=false
 }
 function change(){
   after=v?.after??'';
   editing=true;
   s.consent=false
 }
 function refresh(){
   after='';
   editing=false;
   void s.list()
 }
 onMount(()=>{
   void s.list();
   const timer=window.setInterval(()=>void s.keep(),4500);
   return ()=>{window.clearInterval(timer);void s.close()}
 });
</script>

<div class="editor" data-editor>
  <div class="paper-bar">
    <div class="paper-safety"><Icon name="lock-keyhole" size={15}/>{label('local')}</div>
    <button data-editor-end onclick={exit}>{label(s.busy?'stop':'end')}</button>
  </div>
  {#if !v||!s.chosen}
    <div class="paper-panel import-editor">
      <h3>{label('pick')}</h3>
      <p>{label('privacy')}</p>
      <div class="scope">
        {#each ['word','excel','powerpoint','notepad'] as app}
          <div><strong>{label(app)}</strong><small>{label('scope.'+app)}</small></div>
        {/each}
      </div>
      {#if s.choices}
        {#each s.choices as item}
          <div class="editor-window" data-editor-window={item.slot}>
            <div>
              <small>{origin(item)}</small>
              <strong><bdi>{item.title}</bdi></strong>
              <small>{label('position',{x:item.bounds[0],y:item.bounds[1],w:item.bounds[2],h:item.bounds[3]})}</small>
            </div>
            {#if item.issue}
              <small class="paper-alert">{label('err.'+item.issue)}</small>
            {:else}
              <button data-editor-choose={item.slot} disabled={s.busy} onclick={()=>s.choose(item.slot)}>{label('choose')}</button>
            {/if}
          </div>
        {:else}
          <p data-editor-empty>{label('empty')}</p>
        {/each}
      {/if}
      <button data-editor-refresh disabled={s.busy} onclick={refresh}><Icon name="refresh-cw"/>{label('refresh')}</button>
    </div>
  {:else}
    {@const writing=v.stage==='review'&&!editing}
    {@const changed=v.stage==='applied'||v.stage==='undone'}
    {@const failed=v.stage==='conflict'||v.stage==='detached'||v.stage==='unverified'}
    <div class="paper-panel import-editor">
      <div class="import-title">
        <div>
          <small data-editor-release>{origin(s.chosen)}</small>
          <h3><bdi>{s.chosen.title}</bdi></h3>
        </div>
        <button disabled={s.busy} data-editor-relist onclick={refresh}>{label('another')}</button>
      </div>
      <div class="import-recap">
        <span>{position(v.place)}</span>
        <span>{label('range',{a:v.range.start+1,b:v.range.end})}</span>
        <span>{label('modified.'+v.modified)}</span>
        <span>{label('autosave.'+v.autosave)}</span>
      </div>
      <strong data-editor-stage={v.stage} role="status" class:paper-alert={failed||v.stage==='paused'} class:paper-success={changed}>
        {label(v.undo&&v.stage==='review'?'undoReview':v.stage)}
      </strong>
      {#if v.focus_changed}<p class="paper-alert">{label('focus')}</p>{/if}
      {#if v.rebased&&!failed&&!changed}<p data-editor-rebased>{label('rebased')}</p>{/if}
      {#if v.reason&&v.stage!=='unverified'}<p class="paper-alert">{label('err.'+v.reason)}</p>{/if}
      {#if v.stage==='ready'||editing}
        <div class="context" data-editor-original><span>{v.prefix}</span><mark>{v.before}</mark><span>{v.suffix}</span></div>
        <label>{label('type')}
          <textarea data-editor-replacement rows="3" spellcheck="false" maxlength="8000" bind:value={after} disabled={s.busy}></textarea>
        </label>
        <div class="import-confirm">
          <button class="paper-primary" data-editor-preview disabled={s.busy||!after.trim()||after===v.before} onclick={()=>preview()}>{label('preview')}</button>
          <button data-editor-shorten disabled={s.busy} onclick={()=>preview(true)}>{label('shorten')}</button>
          {#if editing}<button disabled={s.busy} onclick={()=>editing=false}>{label('cancel')}</button>{/if}
        </div>
      {:else}
        <div class="import-compare">
          <div><small>{label(v.undo?'inserted':'before')}</small><p data-editor-before>{v.before}</p></div>
          {#if v.after!==null}
            <div><small>{label(changed?'checked':v.undo?'restore':'proposal')}</small><p data-editor-proposal>{v.after}</p></div>
          {/if}
          {#if v.stage==='conflict'}
            <div class="current"><small>{label('current')}</small><p data-editor-current>{v.current===null?label('ambiguous'):v.current||label('removed')}</p></div>
          {/if}
        </div>
        {#if v.after&&!failed}
          {#each facts(v.before,v.after) as row}
            <div class="editor-facts"><small>{w('compare.'+row.kind)}</small><span>{row.before}</span> → <b>{row.after}</b></div>
          {/each}
        {/if}
      {/if}
      {#if writing}
        {#if !v.undo}<button data-editor-edit disabled={s.busy} onclick={change}><Icon name="pencil"/>{label('edit')}</button>{/if}
        {#if v.autosave!=='no'}
          <label class="consent">
            <input type="checkbox" data-editor-accept disabled={s.busy} bind:checked={s.consent}/>
            <span>{label(v.autosave==='yes'?'warnYes':'warnUnknown')}</span>
          </label>
        {/if}
      {:else if v.stage==='paused'}
        <button data-editor-continue disabled={s.busy} onclick={()=>s.step({kind:'continue'})}>{label('continue')}</button>
      {:else if v.stage==='unverified'}
        <button data-editor-verify disabled={s.busy} onclick={()=>s.step({kind:'verify'})}>{label('verify')}</button>
      {:else if changed}
        <p>{label('disk')}</p>
        {#if v.stage==='applied'}
          <button disabled={s.busy} data-editor-undo onclick={()=>s.step({kind:'undo'})}>{label('undo')}</button>
        {/if}
      {/if}
      {#if s.canCopy}
        <div class="copies">
          <small>{label('copy')}</small>
          <div class="import-confirm">
            {#if v.after&&!editing}
              <button class="paper-primary" data-editor-copy disabled={s.busy} onclick={()=>s.save('proposal')}><Icon name="copy"/>{label(v.undo?'copyRestore':changed?'copyResult':'copyAfter')}</button>
            {/if}
            <button data-editor-backup disabled={s.busy} onclick={()=>s.save('before')}>{label(v.undo?'copyInserted':'copyBefore')}</button>
            {#if writing}
              <button data-editor-insert disabled={!s.canInsert} onclick={()=>s.insert()}><Icon name="pencil"/>{label(v.undo?'confirmUndo':'insert')}</button>
            {:else if failed}
              <button data-editor-keep disabled={s.busy} onclick={exit}>{label('keep')}</button>
            {/if}
          </div>
          {#if s.saved}<div class="paper-success" data-editor-saved role="status"><Icon name="check"/>{label('saved')} · <bdi>{s.saved.name}</bdi></div>{/if}
        </div>
      {/if}
    </div>
  {/if}
  {#if s.error}<p role="alert" data-editor-error class="paper-alert">{label('err.'+s.error)}</p>{/if}
  {#if s.busy}<p role="status">{w('busy')}</p>{/if}
</div>

<style>
 .editor{max-width:930px;margin-inline:auto}
 .editor .paper-bar{gap:9px;flex-wrap:wrap}
 .scope{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:12px;background:var(--soft);padding:15px;border-radius:14px}
 .scope>div,.editor-window>div{display:grid;gap:3px}
 .scope strong{font-size:14px}
 .editor-window{display:flex;align-items:center;justify-content:space-between;flex-wrap:wrap;gap:12px;padding-top:12px;border-top:1px solid var(--line)}
 .editor-window>div{flex:1 1 210px}
 .editor-window small.paper-alert{flex:1 1 180px}
 .editor .import-compare .current{grid-column:1/-1;background:color-mix(in srgb,var(--warning) 10%,transparent)}
 .context{white-space:pre-wrap;color:var(--sub);line-height:1.7;background:var(--soft);padding:16px;border-radius:14px}
 .context mark{color:var(--ink);background:color-mix(in srgb,var(--accent) 21%,transparent);border-radius:4px}
 .editor-facts{display:flex;flex-wrap:wrap;align-items:baseline;gap:7px;font-variant-numeric:tabular-nums}
 .import-editor label.consent{display:flex;align-items:start;gap:10px;border:1px solid color-mix(in srgb,var(--warning) 35%,transparent);line-height:1.6;padding:12px;border-radius:14px;color:var(--warning)}
 [data-editor] .consent input{flex:none;margin:2px 0;width:18px;height:18px;min-height:0;padding:0;accent-color:var(--accent)}
 .copies{display:grid;gap:11px;border-top:1px solid var(--line);padding-top:14px}
 @container papers (max-width:460px){
    .scope{grid-template-columns:1fr}
    .editor-window button{width:100%}
 }
</style>

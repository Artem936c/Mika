<script lang="ts">
  import { t } from '../i18n';
  import Icon from '../Icon.svelte';
  import { personal } from './editor.svelte';
  import { desk } from './board.svelte';
  import { definition, sizes, type Slot } from './catalog';
  import Sheet from './Sheet.svelte';
  let {entry,onclose}:{entry:Slot;onclose:()=>void}=$props();
  let spec=$derived(definition(entry.key));
  let at=$derived(desk.visible.findIndex(w=>w.key===entry.key));
  function shift(by:number) {
    const before=desk.list.findIndex(v=>v.key===desk.visible[at+by]?.key);
    if(before>=0) desk.place({type:'move',key:entry.key,to:before});
  }
  function resize(k:'x'|'y'|'width'|'height', event:Event) {
    const value=(event.currentTarget as HTMLInputElement).valueAsNumber;
    if(Number.isFinite(value)) desk.place({type:'patch',key:entry.key,[k]:value});
  }
  function toggle(k:'pinned'|'top'|'through'){
    const n=desk.visible.filter(w=>w.pinned).length;
    const offset=k==='pinned' && !entry.pinned && entry.x===24 && entry.y===24 && n?
      {x:24+28*n,y:24+28*n}:{};
    desk.place({type:'patch',key:entry.key,[k]:!entry[k],...offset});
  }
</script>

<Sheet title={t(spec.name)} {onclose}>
  <div class="editor">
    <div class="row"><strong>{t('board.resize')}</strong>
      {#each sizes as size}
        <button data-size={size} aria-pressed={entry.size===size}
          onclick={()=>desk.place({type:'patch',key:entry.key,size})}>{size}</button>
      {/each}
      <button data-earlier disabled={at===0} title={t('board.moveBefore')} aria-label={t('board.moveBefore')} onclick={()=>shift(-1)}><Icon name="arrow-left"/></button>
      <button disabled={at===desk.visible.length-1} title={t('board.moveAfter')} aria-label={t('board.moveAfter')} onclick={()=>shift(1)}><Icon name="arrow-right"/></button>
    </div>
    <label class="pin"><input type="checkbox" data-pin checked={entry.pinned} onchange={()=>toggle('pinned')}/>{t('board.pin')}</label>
    {#if entry.pinned}
      <div class="dims">
        {#each ['width','height','x','y'] as k}
          {@const key=k as 'width'|'height'|'x'|'y'}
          <label>{t(`board.${key}`)}<input type="number" step="1" value={entry[key]} onchange={e=>resize(key,e)}/></label>
        {/each}
      </div>
      <label><input type="checkbox" checked={entry.top} onchange={()=>toggle('top')}/>{t('board.top')}</label>
      <label><input type="checkbox" data-through checked={entry.through} onchange={()=>toggle('through')}/>{t('board.through')}</label>
      {#if entry.through}<small>{t('board.pinInfo')}</small>{/if}
    {/if}
    {#if !desk.masked}
      <button data-design-tile onclick={()=>{onclose();personal.edit(entry.key)}}><Icon name="sliders-horizontal" size={15}/>{t('pw.open')}</button>
    {/if}
    <div class="row last">
      <button data-hide-widget onclick={()=>{desk.place({type:'hide',key:entry.key});onclose()}}><Icon name="eye-off" size={14}/>{t('board.hide')}</button>
      <button data-finish-edit class="primary" onclick={onclose}>{t('board.finish')}</button>
    </div>
  </div>
</Sheet>

<style>
  .editor{display:grid;gap:15px;font-size:14px}
  .row,label,button{display:flex;align-items:center;gap:8px}
  .row{flex-wrap:wrap}
  strong,.last button:first-child{margin-right:auto}
  .dims{display:grid;grid-template-columns:repeat(4,1fr);gap:8px}
  .dims label{display:grid;min-width:0;color:var(--ink3);font-size:12px}
  .pin,.last{border-top:1px solid var(--line);padding-top:16px}
  button,input[type=number]{border:1px solid var(--line);border-radius:10px;background:var(--line);min-width:35px;
    font:inherit;font-size:13px;font-weight:620;min-height:34px;justify-content:center;color:var(--ink);padding:7px 10px}
  input[type=number]{width:100%;background:var(--panel)}
  button,input[type=checkbox],label{cursor:pointer;accent-color:var(--ink-v)}
  button:hover{background:var(--line2)}
  button:disabled{opacity:.45;cursor:default}
  .primary,button[aria-pressed=true]{color:#18132e;background:var(--accent,#bca5ff)}
  .primary{padding-inline:18px}
  small{color:var(--ink3)}
</style>

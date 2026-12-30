<script lang="ts">
  import Icon from './Icon.svelte';
  import { t } from './i18n';
  import { planner } from './widgets/planner.svelte';
  import { clockAt, dateAt } from './widgets/day';
  import { invoke } from '@tauri-apps/api/core';
  import { difference, PASTABLE, SELECTION_ACTIONS, type Selection, type Recipe, type Rewrite, type Transform } from './selection';

  let {
    selection,
    busy,
    onaction,
    onpaste,
    onclose,
  }: {
    selection: Selection;
    /** She is answering: the buttons wait. */
    busy: boolean;
    onaction: (id: string, action: string) => Promise<Rewrite | null>;
    /** Resolves when the answer is in place; rejects with the reason. */
    onpaste: (id: string, preview: string) => Promise<void>;
    onclose: (id: string) => void;
  } = $props();

  let captured=$state('');
  let quotes=$derived(planner.view?.notes.filter(n=>!!n.quote)??[]);
  async function capture(id?:number) {
    if(!planner.visible||busy||saving||pending||planner.saving)return;
    const source=selection.id;
    const title=[t('plan.quote'),selection.app,dateAt(planner.now),clockAt(planner.now)].filter(Boolean).join(' · ');
    const ok=await planner.change(id?{type:'compare',id,selection:source}:
      {type:'note',entry:{id:null,title,body:'',event:null},selection:source});
    if(source!==selection.id||!planner.visible)return;
    if(ok){
      captured=source;
      note=t(id?'plan.matched':'plan.savedQuote');
    }else note=t(planner.error??'home.error');
  }
  let recipes=$state<Recipe[]|null>(null);
  let saving=$state(false);
  let title=$state('');
  let operation=$state<Transform>('compact');
  let local=$state(false);
  let mismatch=$state(false);
  async function list(create=false) {
    if(saving||pending||busy)return;
    if(!create&&recipes){recipes=null;return;}
    saving=true;
    note='';
    try {
      recipes=await invoke<Recipe[]>('selection_recipes',{id:selection.id,
        name:create?title.trim():null,operation:create?operation:null});
      title='';
    }catch{note=t('selection.off');}
    finally{saving=false;}
  }
  let chosen = $state('');
  let note = $state('');

  let pending = $state(false);
  let compare=$state(false);
  let spent=$state(false);
  let reviewId=$state<string|null>(null);
  let preview = $state<string | null>(null);

  async function pick(action: string) {
    if (pending || busy) return;
    chosen = action;
    spent=compare=local=mismatch=false;
    preview = reviewId = null;
    pending = true;
    note = t('selection.working');
    try {
      const result = await onaction(selection.id, action);
      if(result && (PASTABLE.has(action) || action.startsWith('skill/'))){
        preview=result.text;
        reviewId=result.preview_id;
        spent=!result.can_replace||!reviewId;
        local=result.local;
        mismatch=result.facts_changed;
        recipes=null;
      }
      note = '';
    } catch (e) {
      note = e instanceof Error ? e.message : String(e);
    } finally {
      pending = false;
    }
  }

  async function paste() {
    if (busy || pending || spent || !preview || !reviewId) return;
    spent=true;
    pending = true;
    note = t('selection.inserting');
    try {
      await onpaste(selection.id,reviewId);
      note = t('selection.pasted');
      preview = null;
    } catch (e) {
      note = e instanceof Error ? e.message : String(e);
    } finally {
      pending = false;
    }
  }
</script>

<div class="sel">
  <div class="hd">
    <Icon name="term" size={14} />
    <span>{t('selection.title', { app: selection.app || '—' })}</span>
    <button class="x" title={t('selection.close')} aria-label={t('selection.close')} onclick={() => onclose(selection.id)}><Icon name="x" size={13} /></button>
  </div>
  <p class="txt">{selection.text}</p>
  <div class="acts">
    {#each SELECTION_ACTIONS as a (a)}
      <button class="bt" class:pri={chosen === a} disabled={busy || pending} onclick={() => pick(a)}>{t(`selection.${a}`)}</button>
    {/each}
    <button class="bt" data-recipes aria-expanded={recipes!==null} disabled={pending||busy||saving} onclick={()=>list()}>
      <Icon name="zap" size={13}/>{t('selection.skill')}
    </button>
    {#if planner.visible&&planner.view?.writing}
      <button class="bt" data-save-quote disabled={pending||busy||saving||planner.saving||captured===selection.id} onclick={()=>capture()}>
        <Icon name="notebook-pen" size={13}/>{t('plan.capture')}
      </button>
      {#if quotes.length}
        <select class="bt quotes" data-compare-quote disabled={pending||busy||saving||planner.saving} aria-label={t('plan.compare')}
          onchange={e=>{const n=Number(e.currentTarget.value);e.currentTarget.value='';if(n)void capture(n);}}>
          <option value="">{t('plan.compare')}</option>
          {#each quotes as q (q.id)}<option value={q.id}>{q.title}</option>{/each}
        </select>
      {/if}
    {/if}
  </div>
  {#if recipes}
    <div class="recipe">
      <div class="acts">
        {#each recipes as r (r.id)}
          <button data-skill class="bt" title={t(`selection.${r.operation}`)} disabled={busy||pending||saving}
            onclick={()=>pick('skill/'+r.id+'/'+r.operation)}><Icon name="play" size={13}/>{r.name}</button>
        {/each}
      </div>
      <form class="acts" onsubmit={e=>{e.preventDefault();if(title.trim())void list(true)}}>
        <input data-recipe-name bind:value={title} maxlength="60" aria-label={t('selection.name')} placeholder={t('selection.name')}/>
        <select data-operation bind:value={operation} aria-label={t('selection.test')}>
          <option value="compact">{t('selection.compact')}</option>
          <option value="bullets">{t('selection.bullets')}</option>
          <option value="unique">{t('selection.unique')}</option>
        </select>
        <button class="bt" data-save-recipe type="submit" disabled={saving||busy||pending||!title.trim()}>{t('selection.create')}</button>
      </form>
      <span class="note">{t('selection.rule')}</span>
    </div>
  {/if}
  {#if preview}
    {@const delta=difference(selection.text,preview)}
    <div class="preview">
      <div class="acts">
        <span class="note">{t('selection.result')} · {t('selection.count',{old:delta.from,now:delta.to})}</span>
        <button class="toggle" aria-pressed={compare} onclick={()=>compare=!compare}>{t(compare?'selection.plain':'selection.compare')}</button>
      </div>
      {#if compare}
        <p class="txt">{delta.begin}<del>{delta.before}</del><ins>{delta.after}</ins>{delta.end}</p>
      {:else}
        <p class="txt">{preview}</p>
      {/if}
    </div>
    {#if local}<span data-local class="local">{t('selection.private')}</span>{/if}
    {#if mismatch}<span class="mismatch">{t('selection.facts')}</span>{/if}
    {#if !spent || pending}
      <div class="acts">
        <button class="bt pri" disabled={busy || pending} onclick={paste}><Icon name="check" />{t('selection.paste')}</button>
      </div>
    {:else}
      <span class="note">{t('selection.kept')}</span>
    {/if}
  {/if}
  {#if note}<span class="note" role="status">{note}</span>{/if}
</div>

<style>
  .sel {
    flex: none;
    max-height: max(170px,55%);overflow-y:auto;box-sizing:border-box;
    margin: 0 14px 10px;
    padding: 12px 14px;
    border-radius: 20px;
    background: var(--glass);
    border: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    gap: 9px;
  }
  .hd {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11px;
    font-weight: 800;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--mute);
  }
  .hd span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .x {
    margin-left: auto;
    background: none;
    border: 0;
    color: var(--mute);
    cursor: pointer;
    padding: 2px;
    display: flex;
  }
  .txt {
    margin: 0;
    font-size: 13px;
    line-height: 1.4;
    max-height: 58px;
    overflow: auto;
    white-space: pre-wrap;
    word-break: break-word;
    user-select: text;
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    align-items: center;
  }
  .sel>*{flex-shrink:0}
  .quotes{max-width:190px;min-width:0;text-overflow:ellipsis}.quotes option{color:var(--ink);background:var(--panel)}
  .recipe{display:grid;gap:8px}
  .recipe input,.recipe select{min-width:0;flex:1 1 150px;background:var(--panel);color:var(--ink2);
    padding:7px 9px;font-size:13px;border-radius:11px;border:1px solid var(--line2)}
  .local{font-size:12px;color:var(--ok)}
  .mismatch{font-size:12px;color:var(--warn)}
  .toggle{border:0;color:var(--ink-v);background:none;font-size:12px;cursor:pointer;padding:0}
  .toggle:hover{text-decoration:underline}
  del{background:rgba(255,110,120,.12);color:var(--bad-ink)}
  ins{background:rgba(119,247,176,.12);color:var(--ok);text-decoration:none}
  .preview {
    padding-top: 7px;
    border-top: 1px solid var(--line);
    display: grid;
    gap: 4px;
  }
  .note {
    font-size: 12px;
    color: var(--mute);
  }
</style>

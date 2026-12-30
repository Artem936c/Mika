<script lang="ts">
  import {t} from '../i18n';
  import {inbox as box} from './inbox.svelte';
  import {planner} from './planner.svelte';
  import {clockAt,dateAt} from './day';
  import {provider,label,type Message,type Scope} from './inbox';

  let {row,scope}:{row:Message;scope:Scope}=$props();
  const draft=$derived(box.data?.view.draft);
  const canPost=$derived(scope.provider==='telegram'||box.data?.choices.writable);
  let mode=$state<'task'|'signal'|'draft'|null>(null);
  let text=$state(''),when=$state(''),saved=$state(false);
  const full=$derived(box.original?.id===row.id?box.original.text:null);
  function watch(node:HTMLElement,ticket:number){
    let stop=ticket?box.watch(node,ticket):undefined;
    return {update(next:number){stop?.();stop=next?box.watch(node,next):undefined;},destroy(){stop?.();}};
  }
  function edit(kind:typeof mode){
    saved=false;mode=kind;box.original=null;
    text=kind==='draft'?(draft?.id===row.id?draft.text:''):kind?(row.subject||row.text).slice(0,160):'';
    const future=new Date(Date.now()+1800000);
    when=new Date(future.getTime()-future.getTimezoneOffset()*60000).toISOString().slice(0,16);
  }
  async function apply(){
    if(!text.trim()||!mode)return;
    if(mode==='draft'){
      if(await box.run({action:'draft',id:row.id,text:text.trim()}))edit(null);
    }else{
      const ok=await planner.change(mode==='task'?{type:'task',
        entry:{text:text.trim(),id:null,minutes:null,owner:'me',after:null,due:null,run:null}}:
        {type:'signal',entry:{type:'alarm',title:text.trim(),when,repeat:'none',sound:'quiet'}});
      if(ok){edit(null);saved=true;}
    }
  }
</script>
<div class="message">
  <div class="head">
    <span>{label('reason.'+row.reason)}</span>
    <small>{dateAt(row.at)} · {clockAt(row.at)}</small>
  </div>
  <div>
    <strong><bdi>{row.author}</bdi></strong>
    <small>{provider(scope.provider)} · <bdi>{scope.label}</bdi></small>
  </div>
  {#if row.subject}<strong><bdi>{row.subject}</bdi></strong>{/if}
  {#if full!==null}
    <div class="quote" data-full-text><bdi>{full}</bdi></div>
  {:else}
    <div class="quote"><bdi>{row.text}</bdi></div>
  {/if}
  <div class="row">
    <button class="text" data-show-original disabled={box.busy} onclick={()=>{if(full!==null)box.original=null;else void box.originalFor(row.id)}}>
      {full!==null?t('inb.back'):t('inb.original')}
    </button>
    {#if row.answered}<small>{t('inb.answered')}</small>{/if}
    {#if row.resolved}<small>{t('inb.resolved')}</small>{/if}
  </div>
  {#if row.outcome}<p class:warning={row.outcome!=='accepted'} role="status">{label('outcome.'+row.outcome)}</p>
  {:else if !row.outgoing&&!row.can_reply&&!row.resolved}<small>{t('inb.unsafe')}</small>{/if}
  {#if saved}<p data-plan-saved role="status">{t('inb.saved')}</p>{/if}
  {#if mode==='draft'||(draft?.id===row.id&&!mode)}
    <section class="paper" use:watch={canPost&&!mode&&draft?draft.ticket:0}>
      <div>
        <strong>{t('inb.destination',{provider:provider(scope.provider)})}</strong>
        <small><bdi>{scope.account}</bdi> → <bdi>{scope.provider==='telegram'?scope.label:row.author}</bdi></small>
      </div>
      {#if scope.group}<small class="warning">{t('inb.replyInGroup')}</small>{/if}
      {#if mode==='draft'}
        <label>{t('inb.draft')}<textarea data-reply-text bind:value={text} rows="3" maxlength="2000" autocomplete="off" spellcheck="false"></textarea></label>
        <div class="row">
          <button data-save-reply class="primary" disabled={box.busy||!text.trim()} onclick={apply}>{t('inb.save')}</button>
          <button onclick={()=>edit(null)}>{t('inb.cancel')}</button>
        </div>
      {:else if draft}
        {@const ticket=draft.ticket}
        <div class="quote" data-review-draft><bdi>{draft.text}</bdi></div>
        {#if !canPost}<small>{t('inb.error.no_send')}</small>
        {:else}<small data-voice-draft>{t('inb.voice')}</small>{/if}
        <div class="row">
          <button data-send-reply class="primary" disabled={box.busy||!canPost} onclick={()=>box.run({action:'send',ticket})}>{t('inb.send')}</button>
          <button disabled={box.busy} onclick={()=>edit('draft')}>{t('inb.edit')}</button>
          <button class="text" disabled={box.busy} onclick={()=>box.run({action:'discard'})}>{t('inb.delete')}</button>
        </div>
      {/if}
    </section>
  {:else if mode}
    <section class="paper">
      <label>{t('inb.task')}<input type="text" maxlength="160" bind:value={text}/></label>
      {#if mode==='signal'}<label>{t('inb.clock')}<input type="datetime-local" bind:value={when}/></label>{/if}
      <small>{t('inb.note')}</small>
      {#if planner.error}<small class="warning">{t(planner.error)}</small>{/if}
      <div class="row">
        <button class="primary" data-plan-save disabled={planner.saving||!text.trim()||(mode==='signal'&&!when)}
          onclick={apply}>{mode==='task'?t('inb.create'):t('inb.remind')}</button>
        <button onclick={()=>edit(null)}>{t('inb.cancel')}</button>
      </div>
    </section>
  {:else}
    <div class="row">
      {#if row.can_reply&&!draft}<button class="primary" data-prepare-reply disabled={box.busy} onclick={()=>edit('draft')}>{t('inb.prepare')}</button>{/if}
      <button data-inbox-task onclick={()=>edit('task')}>{t('inb.create')}</button>
      <button onclick={()=>edit('signal')}>{t('inb.remind')}</button>
      <button class="text" disabled={box.busy} onclick={()=>box.run({action:'resolve',id:row.id,done:!row.resolved})}>{row.resolved?t('inb.undo'):t('inb.resolve')}</button>
    </div>
  {/if}
</div>

<script lang="ts">
  import {onMount,onDestroy,tick,untrack} from 'svelte';
  import {invoke} from '@tauri-apps/api/core';
  import {dateLocale} from '../i18n';
  import Icon from '../Icon.svelte';
  import {word as w} from './create';
  import {label,type WindowPick} from './demo';
  import {studio as s,title} from './studio.svelte';
  import {prepare,steps,decide,positions,type Decision,type Receipt,type Session} from './replay';

  const t=(id:string)=>w('desktop.'+id);
  const draft=untrack(()=>s.draft!),flow=draft.flow,base=draft.version!;
  const path=steps(flow);
  const reset=()=>Object.fromEntries(flow.params.map(p=>[p.id,p.kind==='window'?'':draft.once[p.id]??p.preset??'']));
  let entries=$state<Record<string,string>>(reset());
  let ticket=$state.raw<Session|null>(null),options=$state.raw<WindowPick[]>([]);
  let busy=$state(false),error=$state(''),alive=true,epoch=0;
  let proof=$state.raw<Receipt|null>(null);
  const saves=path.filter(n=>n.op.step.action==='press'&&['save','save_copy','export'].includes(n.op.step.target));
  let selected=$state(0),panel=$state<HTMLElement>();
  const input=$derived(prepare(flow,options,entries));
  const view=$derived(ticket?.view);
  const active=$derived(path.find(n=>n.id===view?.step));
  const version=$derived(view?.version??base);
  const done=$derived(!!proof||view?.phase==='done');
  const marker=$derived(view?.choices.find(c=>c.number===selected));
  const count=$derived((view?.manual??0)+(view?.verified??0));
  const month=(i:number)=>new Date(2026,i,1).toLocaleString(dateLocale(),{month:'long'});
  const call=<T,>(request:object)=>invoke<T>('replay_task',{request});
  const release=(session:number)=>call({action:'close',session}).catch(()=>{});
  function stop(reason='blocked'){
    ++epoch;
    if(ticket&&!done)void release(ticket.session);
    busy=false;options=[];entries={};error=reason;
  }
  function back(){
    const changed=version.revision!==base.revision;
    if(!done&&!error)stop();
    s.pane='edit';
    if(changed)void s.open(version).then(()=>s.refresh());
  }
  async function open(){
    if(!alive||busy)return;
    const old=ticket?.session,seq=++epoch;
    options=[];ticket=null;proof=null;entries=reset();error='';busy=true;
    try{
      if(old)await release(old);
      if(!alive||seq!==epoch)return;
      const response=await call<Session>({action:'list',version:base});
      if(!alive||seq!==epoch){void release(response.session);return}
      ticket=response;options=response.choices;
    }catch(e){if(alive&&seq===epoch)stop(e==='stopped'?'blocked':'unavailable')}
    finally{if(alive&&seq===epoch)busy=false}
  }
  async function recover(step:string){
    if(busy||!ticket||view||error||done)return;
    const {session,turn}=ticket,seq=epoch;
    busy=true;
    try{
      const summary=await invoke<Receipt>('replay_verify',{session,turn,step});
      if(!alive||epoch!==seq)return;
      proof=summary;options=[];entries={};
    }catch(e){
      if(alive&&epoch===seq)stop('copyError.'+String(e));
    }finally{
      if(alive&&epoch===seq)busy=false;
    }
  }
  async function act(decision?:Decision|null){
    if(!alive||busy||error||!ticket||decision===null||!decision&&!input)return;
    const seq=epoch;
    let request:object=decision?{action:'advance',decision}:{action:'begin',...input};
    busy=true;selected=0;
    if(!decision)s.consume();
    try{
      while(alive&&ticket&&seq===epoch){
        const {session,turn}=ticket;
        const reply:Session=await call<Session>({...request,session,turn});
        if(!alive||seq!==epoch||session!==reply.session||turn+1!==reply.turn||!reply.view){
          void release(reply.session);
          if(alive&&seq===epoch)stop();
          return;
        }
        ticket=reply;
        if(reply.view.phase!=='ready'){
          if(reply.view.phase==='done'){options=[];entries={}}
          return;
        }
        request={action:'advance',decision:{kind:'next'}};
      }
    }catch(e){if(alive&&seq===epoch)stop(e==='input'?'invalid':e==='stopped'?'blocked':'unavailable')}
    finally{
      if(alive&&seq===epoch){
        busy=false;
        await tick();
        if(alive&&seq===epoch)panel?.scrollIntoView({block:'nearest'});
      }
    }
  }
  onMount(()=>{
    void open();
    const timer=setInterval(()=>{
      if(!ticket||error||busy||done)return;
      const seq=epoch;
      void call({action:'check',session:ticket.session}).catch(()=>{
        if(alive&&seq===epoch&&!busy&&!done)stop()
      });
    },1250);
    return ()=>clearInterval(timer);
  });
  onDestroy(()=>{alive=false;if(ticket&&!done&&!error)void release(ticket.session)});
</script>

{#snippet receipt(file:Receipt,preview=false)}
  <div class="stack proof" data-replay-receipt={preview?'preview':file.reused?'existing':'new'}>
    {#if !preview}<b class="bar good"><Icon name="circle-check"/>{t(file.reused?'reused':'confirmed')}</b>{/if}
    <div class="bar"><bdi>{file.source}</bdi><Icon name="arrow-right"/><bdi>{file.destination}</bdi></div>
    <small>{t('number')} № {file.attempt} · {file.bytes.toLocaleString(dateLocale())} {t('bytes')}</small>
  </div>
{/snippet}
<section class="card stack desk" data-scheme-session data-replay={error?'error':proof?'proof':view?.phase??'pick'}>
  <div class="bar">
    <span class="symbol"><Icon name="mon" size={20}/></span>
    <span class="title flex1"><small>{t('title')} · v{version.revision}</small><b>{flow.name}</b></span>
    {#if (view||busy)&&!error&&!done}
      <button class="danger" data-replay-stop onclick={()=>stop()}><Icon name="square"/>{w('stopRun')}</button>
    {:else}
      <button data-run-close onclick={back}><Icon name="x"/>{w('done')}</button>
    {/if}
  </div>
  {#if version.revision!==base.revision}
    <div class="bar good" data-replay-saved><Icon name="circle-check"/>{t('change')} · v{base.revision} → v{version.revision}</div>
  {/if}
  {#if error}
    <div class="bar warn" role="alert"><Icon name="alert"/><span class="flex1">{t(error)}</span></div>
    {#if !view}<div class="bar"><button data-replay-refresh onclick={open}><Icon name="refresh-cw"/>{t('refresh')}</button></div>{/if}
  {:else if proof}
    {@render receipt(proof)}
    <small>{t('proofOnly')}</small>
  {:else if !view}
    <div class="hint">{t('scope')}</div>
    <div class="bar"><h3 class="flex1">{t('pick')}</h3>
      <button data-replay-refresh disabled={busy} onclick={open}><Icon name="refresh-cw"/>{t('refresh')}</button>
    </div>
    {#if !busy&&!options.length}<div class="bar warn">{t('empty')}</div>{/if}
    <div class="grid">
      {#each flow.params.filter(p=>p.kind==='window') as p}
        <label><b>{p.name}</b>
          <select data-replay-window={p.id} disabled={busy} bind:value={entries[p.id]}>
            <option value="">{w('select')}</option>
            {#each options as win}
              <option value={String(win.token)} disabled={flow.params.some(other=>other.kind==='window'&&other.id!==p.id&&entries[other.id]===String(win.token))}>
                {win.title} · {win.process}
              </option>
            {/each}
          </select>
        </label>
      {/each}
    </div>
    {#if flow.params.some(p=>p.kind!=='window')||path.some(n=>n.op.step.action==='toggle')}
      <h3>{t('values')}</h3>
      <div class="grid">
        {#each flow.params.filter(p=>p.kind!=='window') as p}
          {@const use=path.find(n=>n.op.value===p.id)}
          <label><b>{use?label('target.'+use.op.step.target)+' · '+w('step')+' '+(path.indexOf(use)+1):p.name}</b>
            {#if p.kind==='month'}
              <select data-replay-input={p.id} disabled={busy} bind:value={entries[p.id]}>
                <option value="">{w('select')}</option>
                {#each Array(12) as _,i}<option value={String(i+1)}>{month(i)}</option>{/each}
              </select>
            {:else}
              <input autocomplete="off" spellcheck="false" maxlength="256" data-replay-input={p.id} disabled={busy} bind:value={entries[p.id]}/>
            {/if}
          </label>
        {/each}
        {#each path.filter(n=>n.op.step.action==='toggle') as item}
          <label><b>{title(flow,item.id)}</b>
            <select data-replay-input={item.id} disabled={busy} bind:value={entries[item.id]}>
              <option value={undefined}>{w('select')}</option>
              <option value="on">{t('on')}</option><option value="off">{t('off')}</option>
            </select>
          </label>
        {/each}
      </div>
    {/if}
    <div class="bar runbar"><span class="flex1 hint">{t('escape')}</span>
      <button class="primary" data-replay-start disabled={busy||!input} onclick={()=>act()}><Icon name="play"/>{t('run')}</button>
    </div>
  {:else}
    <div class="progress" aria-live="polite">
      <div class="bar"><b class="flex1" class:good={done}>{done?t('done'):t('progress')}</b>
        <span>{count} / {view.total}</span>
      </div>
      <progress value={count} max={view.total}></progress>
      <div class="bar">
        <small>{t('verified')} · {view.verified}</small><small>{t('byOwner')} · {view.manual}</small>
        {#if view.checking}<span class="tag">{t('checkOnly')}</span>{/if}
      </div>
    </div>
    {#if view.saved}{@render receipt(view.saved)}{/if}
    {#if !done}
      <div class="entry stack" data-replay-panel bind:this={panel}>
        {#if active}
          {@const place=options.find(o=>String(o.token)===entries[active.op.window])}
          <div class="bar">
            <span class="tinyid">{count+1}</span>
            <span class="title flex1">
              <small>{place?.title} · {label('do.'+active.op.step.action)}</small>
              <b>{title(flow,active.id)}</b>
            </span>
            {#if active.op.value}<bdi>{entries[active.op.value]}</bdi>{/if}
          </div>
        {/if}
        {#if busy||view.phase==='ready'}
          <div class="hint" role="status">{t('busy')}</div>
        {:else if view.phase==='choose'}
          <h3>{t('choose')}</h3>
          <div class="pick">
            <div class="map" aria-label={t('map')} role="group">
              <small>{t('map')}</small>
              <div class="plot">
                {#each positions(view.choices) as point}
                  <button style:left={point.x+'%'} style:top={point.y+'%'} aria-pressed={selected===point.number}
                    onclick={()=>selected=point.number} aria-label={w('select')+' '+point.number}>{point.number}</button>
                {/each}
              </div>
            </div>
            <div class="stack opts">
              {#each view.choices as c}
                <button data-replay-option={c.number} aria-pressed={selected===c.number} onclick={()=>selected=c.number}>
                  <span class="tinyid">{c.number}</span>
                  <span class="title"><b>{label('target.'+active?.op.step.target)}</b><small>x {c.region[0]} · y {c.region[1]} · {c.region[2]} × {c.region[3]}</small></span>
                </button>
              {/each}
            </div>
          </div>
          {#if marker&&!decide(view.choices,selected,false)}
            <div class="bar warn">{t('conflict')}</div>
          {:else}
            {#if marker?.remember}<small>{t('diff')}</small>{/if}
            <div class="bar">
              <button class="primary" data-replay-once disabled={!marker} onclick={()=>act(decide(view!.choices,selected,false))}>{t('one')}</button>
              {#if marker?.remember}<button data-replay-remember onclick={()=>act(decide(view!.choices,selected,true))}>{t('permanent')}</button>{/if}
            </div>
          {/if}
        {:else if view.phase==='review'&&view.copy}
          <h3>{t('reviewCopy')}</h3>
          {@render receipt(view.copy,true)}
          <div class="hint">{t('copyHint')}</div>
          <div class="bar">
            <button class="primary" data-replay-publish onclick={()=>act({kind:'publish'})}>{t('publish')}</button>
            <button data-replay-discard-copy onclick={()=>act({kind:'discard_copy'})}>{w('cancel')}</button>
          </div>
        {:else}
          {#if view.phase==='manual'&&view.can_copy}
            <h3>{t('copyTitle')}</h3>
            <div class="hint">{t('copyHint')}</div>
            {#if view.copy_error}<div role="alert" class="bar warn">{t('copyError.'+view.copy_error)}</div>{/if}
            <div class="bar">
              <button data-replay-verify-copy class="primary" onclick={()=>act({kind:'verify_copy'})}>{t('checkCopy')}</button>
              {#if !view.verify_only&&!['uncertain','earlier','gone'].includes(view.copy_error??'')}
                <button data-replay-prepare-copy onclick={()=>act({kind:'prepare_copy'})}>{t('prepare')}</button>
              {/if}
            </div>
          {:else}
            <h3>{t(view.phase)}</h3>
            <div class="hint">{t(view.phase+'Hint')}</div>
          {/if}
          <div class="bar">
            {#if view.phase==='occupied'}
              <button data-replay-replace class="primary" onclick={()=>act({kind:'replace'})}>{t('replace')}</button>
            {:else if view.phase==='manual'}
              <button data-replay-manual onclick={()=>act({kind:'manual_done'})}>{t(view.can_copy?'manualLabel':'marked')}</button>
            {:else if view.phase==='paused'}
              <button data-replay-resume class="primary" onclick={()=>act({kind:'resume'})}>{t('resume')}</button>
            {:else if view.phase==='uncertain'}
              <button data-replay-verify class="primary" onclick={()=>act({kind:'verify'})}>{t('verify')}</button>
            {:else if view.phase==='missing'}
              <button data-replay-retry class="primary" onclick={()=>act({kind:'retry'})}>{t('retry')}</button>
            {/if}
          </div>
        {/if}
      </div>
      <small>{t('escape')}</small>
    {/if}
  {/if}
  {#if !error&&!proof&&(!view||done)}
    <div class="steps">
      {#each path as n,i}
        <div class="bar">
          <span class="tinyid">{i+1}</span>
          <span class="flex1">{label('do.'+n.op.step.action)} · {title(flow,n.id)}</span>
          {#if n.op.step.action==='press'||n.op.step.role==='document'||n.op.step.target==='folder'}
            <small>{t('manually')}</small>
          {/if}
          <small>{flow.params.find(p=>p.id===n.op.window)?.name}</small>
        </div>
      {/each}
    </div>
    {#if !view&&saves.length}
      <div class="bar recover">
        <small class="flex1">{t('proofHint')}</small>
        {#each saves as item}
          <button disabled={busy} data-replay-recover={item.id} onclick={()=>recover(item.id)}>
            {t('checkCopy')}{saves.length>1?' · '+w('step')+' '+(path.indexOf(item)+1):''}
          </button>
        {/each}
      </div>
    {/if}
  {/if}
</section>
<style>
  .desk{container-type:inline-size;line-height:1.45}
  .desk .entry{padding:16px}
  .recover{border-top:1px solid var(--line);padding-top:10px}
  .desk .proof{background:var(--line);border-radius:12px;padding:12px;gap:6px}
  .grid,.pick{display:grid;gap:12px;grid-template-columns:repeat(auto-fit,minmax(min(244px,100%),1fr))}
  .grid select,.grid input{min-width:0;max-width:100%;text-overflow:ellipsis;width:100%}
  .progress,.steps{display:grid;gap:8px}
  progress{width:100%;height:6px;border:0;appearance:none}
  progress::-webkit-progress-bar{background:var(--line);border-radius:6px}
  progress::-webkit-progress-value{background:var(--ink-v);border-radius:6px}
  .runbar{padding:8px 0}
  .steps{border-top:1px solid var(--line);padding-top:12px}
  .steps .bar{overflow-wrap:anywhere}
  .map{display:flex;flex-direction:column;border:1px solid var(--line);border-radius:12px;overflow:hidden;min-height:150px}
  .map small{display:block;background:var(--surface);padding:6px 10px;border-bottom:1px solid var(--line)}
  .plot{position:relative;flex:1;background:radial-gradient(circle,var(--line2) 1px,transparent 1.3px) 0 0/13px 13px}
  .desk .plot button{position:absolute;transform:translate(-50%,-50%);border-radius:50%;width:32px;height:32px;min-height:0;background:var(--raised);font-variant-numeric:tabular-nums}
  .desk .plot button[aria-pressed=true]{color:var(--raised);background:var(--ink-v);z-index:1}
  .desk .opts{max-height:200px;overflow:auto;gap:6px}
  .desk .opts button{justify-content:flex-start;text-align:left;min-width:0}
  .desk bdi{max-width:100%;overflow-wrap:anywhere}
  @container (min-width:396px) and (max-width:545px){
    .pick{grid-template-columns:minmax(0,.86fr) minmax(0,1.14fr);gap:8px}
    .map{min-height:112px}
    .desk .entry{padding:10px;gap:7px}
    .desk .opts button{padding:6px}
  }
  @container (max-width:410px){
    .desk .entry{padding:10px}
    .runbar{align-items:stretch;flex-direction:column}
    .runbar .flex1{flex:0 1 auto}
  }
</style>

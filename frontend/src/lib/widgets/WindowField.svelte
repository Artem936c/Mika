<script lang="ts">
  import {desk} from './board.svelte';
  import { fieldType, label, type Design, type Field } from './editor';
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { acceptField, readingText, type FieldView, type Measurement, type WindowList } from './field';
  import Icon from '../Icon.svelte';
  import { t } from '../i18n';

  let { title, help, onchange, masked = false, ondesign, design, collapsed=false,home=false }:
    { title?:string; help?:string; onchange?:(value:Measurement[],task:number|null)=>void; masked?:boolean;
      ondesign?:(fields:Field[])=>void;design?:Design;collapsed?:boolean;home?:boolean } = $props();

  let windows = $state<WindowList | null>(null);
  let task = $state<number | null>(null);
  let view = $state<FieldView | null>(null);
  let pixels = $state(false);
  let busy = $state(false);
  let failed = $state(false);
  let verified=$state<'none'|'checking'|'fail'|'pass'>('none');
  let values=$derived(view?.state==='combined'?view.data.values:view?.state==='reading'?[view.data]:[]);
  let visible=$derived(values.filter(v=>!design||design.fields.includes(fieldType(v))));
  let finished=$derived(values.some(v=>v.kind==='status'&&v.amount==='finished')&&
    !values.some(v=>v.kind==='percent'&&v.amount!==100||v.kind==='seconds'&&v.amount!==0)&&
    !(view?.state==='combined'&&view.data.missing.length));
  let adding=$state(false);
  let waiting = false;
  let version = 0;
  let last = 0;
  let timer = 0;

  const stop = (task:number) => invoke('widget_field',{ task,request:{action:'stop'} }).catch(() => {});
  function close(stopped = true) {
    version++;
    const old = task;
    task = null;
    view = stopped ? {state:'stopped'} : null;
    failed = busy = waiting = false;
    pixels = false;
    verified='none';adding=false;onchange?.([],null);
    if (old !== null) void stop(old);
    if (windows) void invoke('widget_forget').catch(() => {});
    windows = null;
    window.clearTimeout(timer);
  }
  $effect(() => { if (masked && (task !== null || windows || busy)) close(); });

  async function list() {
    if (masked || busy) return;
    close(false);
    const n = version;
    busy = true;
    const result = await invoke<WindowList>('widget_windows').catch(() => null);
    if (n !== version || masked) return;
    busy = false;
    if (!result || !Array.isArray(result.windows)) { failed = true; return; }
    windows = result;
    pixels = result.pixels;
    timer = window.setTimeout(() => close(false), 60000);
  }

  async function open(token:number) {
    if (masked || busy || !windows?.windows.some(w=>w.token === token)) return;
    const n = ++version;
    window.clearTimeout(timer);
    windows = null;
    busy = true;
    const id = await invoke<number>('widget_open',{token}).catch(() => null);
    if (n !== version || masked) {
      if (id) void stop(id);
      return;
    }
    busy = false;
    if (!id || !Number.isSafeInteger(id)) { close(); return; }
    task = id;
    onchange?.([],id);
    await run('numbers');
  }

  async function run(action:'numbers'|'choose'|'draw'|'sample'|'add_numbers'|'add_draw', generation?:number, number?:number) {
    if (!task || masked || busy || (waiting && action === 'sample')) return;
    const id = task;
    const n = ++version;
    if (action !== 'sample') {
      busy = true;
      view = null;
      if(action==='add_numbers'||action==='add_draw')adding=true;
      verified='none';onchange?.([],id);
    }
    failed = false;
    waiting = true;
    const raw = await invoke('widget_field',{ task:id,request:{action,generation,number} }).catch(() => null);
    if (n !== version) return;
    waiting = busy = false;
    const next = acceptField(task,id,raw,masked);
    if (!next) return;
    if (next.state === 'stopped') {
      close();
      failed = raw === null;
      return;
    }
    last = Date.now();
    view = next;
    if(values.length)adding=true;
    if(!finished)verified='none';
    else if(raw&&typeof raw==='object'&&'verified' in raw){
      if(raw.verified===true)verified='pass';
      else if(verified==='pass')verified='none';
    }
    onchange?.(values,id);
  }
  async function verify(){
    if(!finished||!task||masked||verified==='checking')return;
    const id=task;
    verified='checking';
    const ok=await invoke<boolean>('widget_verify',{task:id}).catch(()=>false);
    if(!masked&&id===task&&finished&&verified==='checking'){
      verified=ok?'pass':'fail';
      void run('sample');
    }
  }

  onMount(() => {
    if(home){
      const lease=desk.keeper.take(Date.now(),desk.current,desk.keepPin);
      if(lease){
        task=lease.task;pixels=lease.pixels;last=lease.last;adding=true;
        onchange?.([],task);
        void run('sample');
      }
    }
    const poll = window.setInterval(() => {
      if (!task || busy) return;
      if (Date.now()-last>6500) { close(); failed = true; return; }
      void run('sample');
    },1800);
    const order = listen<{type?:string;order?:{task_id:number;phase:string}}>('mika://event', ({payload:e}) => {
      if (e.type === 'order_updated' && e.order?.task_id === task &&
          ['completed','stopped','paused','failed'].includes(e.order.phase)) close();
    });
    const changes = listen<{action?:string}>('mika://ui', ({payload:e}) => {
      if (e.action !== 'settings_changed' || (!task && !windows && !busy)) return;
      if (windows) close();
      else void run('sample');
    });
    return () => {
      window.clearInterval(poll);
      if(home&&desk.keepPin&&task&&!masked&&!busy&&values.length){
        version++;
        desk.keeper.park({task,pixels,last,profile:desk.current});
        window.clearTimeout(timer);
      }else close(false);
      for (const off of [order,changes]) void off.then(f => f()).catch(() => {});
    };
  });
</script>

<section class="field" data-widget-field={masked ? 'masked' : view?.state || (windows ? 'windows' : 'idle')}>
  <header>
    <Icon name="mon" size={17}/>
    <strong>{title || t('field.title')}</strong>
    {#if task && !masked}
      <span class="tag"><Icon name="shield" size={13}/>{t('field.readOnly')}</span>
    {/if}
    {#if windows || busy && !task}
      <button class="small" onclick={() => close(false)} aria-label={t('field.cancel')}><Icon name="x" size={15}/></button>
    {/if}
  </header>
  {#if masked}
    <p>{t('field.unavailable')}</p>
  {:else if windows}
    {#if !windows.available}
      <p>{t('field.unavailable')}</p>
    {:else if !windows.windows.length}
      <p>{t('field.none')}</p>
    {:else}
      <p>{t('field.authorize')}</p>
      <div class="choices" role="group" aria-label={t('field.source')}>
        {#each windows.windows as win (win.token)}
          <button class="source" onclick={() => open(win.token)}>
            <Icon name="mon" size={16}/>
            <span><bdi>{win.title}</bdi><small><bdi>{win.process}</bdi></small></span>
          </button>
        {/each}
      </div>
    {/if}
  {:else if busy}
    <p role="status">{t('field.wait')}</p>
  {:else if !task}
    <p role="status">{failed ? t('field.disconnect') : view ? t('field.closed') : (help || t('field.help'))}</p>
    <button class="primary" onclick={list}><Icon name="plus" size={15}/>{t('field.start')}</button>
  {:else if values.length}
    {#if collapsed&&finished&&verified==='pass'}
      <p>{t('pw.passed')}</p>
    {:else}
      {#if design?.format==='line'&&visible.length}
        <strong>{visible.map(readingText).join(' · ')}</strong>
      {:else}
        {#each visible as value}
          <div class="value" class:failure={value.kind === 'status' && value.amount === 'error'}>
            <b>{readingText(value)}</b><small>{t('field.online')}</small>
          </div>
          {#if value.kind === 'percent'}
            <progress value={value.amount} max="100" aria-label={title || t('field.title')}></progress>
          {/if}
        {:else}
          <p>{t('pw.needShown')}</p>
        {/each}
      {/if}
      {#if visible.some(v=>v.kind==='percent'&&v.amount===100)&&verified!=='pass'}<p>{t('field.valueOnly')}</p>{/if}
      {#if view?.state==='combined'&&view.data.missing.length}
        <p role="status">{t('pw.missingField')} {view.data.missing.map(label).join(', ')}</p>
      {/if}
      {#if finished}
        {#if verified==='pass'}<p>{t('pw.passed')}</p>
        {:else}
          <button data-file-check disabled={verified==='checking'} onclick={verify}>{t('pw.pickFile')}</button>
          <p>{t(verified==='fail'?'pw.badFile':'pw.fileHelp')}</p>
        {/if}
      {/if}
      <div class="row">
        <button data-field-add onclick={()=>run('add_numbers')}><Icon name="plus" size={14}/>{t('pw.addField')}</button>
        {#if ondesign}
          <button data-field-design class="primary" onclick={()=>ondesign?.(values.map(fieldType))}>{t('pw.fromShown')}</button>
        {/if}
      </div>
    {/if}
  {:else if view?.state === 'drawing'}
    <p>{t('field.drawing')}</p>
  {:else}
    {#if view?.state === 'numbers'}
      {@const options = view.data}
      {#if options.fields.length}
        <p>{t('field.numbered', {n:options.display})}. {t('field.guide')}</p>
        <div class="choices labels">
          {#each options.fields as unit, i}
            <button data-field={i+1} onclick={() => run('choose',options.generation,i+1)}
              aria-label={t('field.choose',{n:i+1,unit:t(`field.unit.${unit}`)})}>
              <b>{i+1}</b>{t(`field.unit.${unit}`)}
            </button>
          {/each}
        </div>
      {:else}
        <p>{t('field.empty')}</p>
      {/if}
    {:else}
      <p>{t('field.needs')}</p>
    {/if}
    <div class="row">
      <button onclick={() => run(adding?'add_numbers':'numbers')}>{t('field.refresh')}</button>
      {#if pixels}
        <button class="primary" onclick={() => run(adding?'add_draw':'draw')}><Icon name="image" size={14}/>{t('field.area')}</button>
      {/if}
    </div>
    {#if !pixels}<p>{t('field.noPixels')}</p>{/if}
  {/if}
  {#if task && !masked}
    <footer>
      <span>Esc × 2</span>
      <button onclick={() => close()}><Icon name="stop" size={14}/>{t('field.stop')}</button>
    </footer>
  {/if}
</section>

<style>
  .field{display:flex;flex-direction:column;align-items:stretch;gap:12px;min-width:0;
    background:var(--raised);border:1px solid var(--line2);border-radius:17px;padding:16px}
  header,.value,footer,.row,.tag,button{display:flex;align-items:center;gap:8px}
  header,footer,.row,.value{flex-wrap:wrap}
  header{font-size:14px;font-weight:720}
  header> :global(i){color:var(--c)}
  header strong{flex:1;overflow-wrap:anywhere;min-width:110px}
  p{margin:0;color:var(--ink2);font-size:12px;line-height:1.6}
  .tag,small,footer span{font-size:11px;line-height:1.5;color:var(--ink3);font-weight:600}
  .tag{gap:5px;color:var(--c)}
  button{cursor:pointer;border:1px solid var(--line2);border-radius:10px;background:var(--line);
    min-height:34px;font-size:12px;font-weight:690;padding:7px 11px;align-self:flex-start;text-align:left}
  button.primary{background:rgba(var(--v-rgb),.18);border-color:rgba(var(--v-rgb),.32);color:var(--ink-v)}
  button:hover{border-color:var(--v-hi);background:rgba(var(--v-rgb),.23)}
  button.small{border-radius:50%;padding:6px;min-height:0}
  .choices{display:grid;gap:6px;max-height:181px;overflow:auto;padding:2px}
  .source{min-width:0;gap:12px}
  .source span{min-width:0;overflow-wrap:anywhere}
  .source small{display:block;margin-top:2px}
  .labels{grid-template-columns:repeat(auto-fit,minmax(min(105px,100%),1fr))}
  .labels b{display:grid;place-items:center;background:rgba(var(--c-rgb),.13);width:20px;height:20px;border-radius:6px;color:var(--c)}
  .value,footer{justify-content:space-between}
  .value b{font-size:clamp(18px,1.55vw,26px);overflow-wrap:anywhere;font-weight:720;font-variant-numeric:tabular-nums}
  .failure b{color:var(--bad-hi)}
  progress{appearance:none;width:100%;border:0;border-radius:6px;height:6px;overflow:hidden;background:var(--line)}
  progress::-webkit-progress-bar{background:var(--line)}
  progress::-webkit-progress-value{background:var(--c)}
  footer{border-top:1px solid var(--line);padding-top:10px}
  footer button{border:0;background:transparent;min-height:30px;padding:0 5px;color:var(--ink2)}
</style>

<script lang="ts">
  import {onMount,onDestroy} from 'svelte';
  import {invoke} from '@tauri-apps/api/core';
  import Icon from '../Icon.svelte';
  import {dateLocale} from '../i18n';
  import {word as w} from './create';
  import {startCall,starts} from './starts.svelte';
  import type {Version} from './model';
  import {sameVersion,decodeClock,displayClock,shortcut,type Rule,type Options} from './starts';

  const {version,phrase}:{version:Version;phrase:string}=$props();
  const label=(id:string)=>w('start.'+id);
  const live=$derived(starts.active.find(row=>sameVersion(row.version,version)));
  const taken=$derived(live&&starts.conflicts.includes(live.id));
  const days=$derived(Array.from({length:7},(_,i)=>new Date(2026,2,2+i).toLocaleDateString(dateLocale(),{weekday:'short'})));
  let open=$state(false),busy=$state(false),capturing=$state(false),saved=$state(false),error=$state('');
  let loaded=$state(false),alive=true,previous=$state<number|null>(null),timer=0,record=0,removing=$state(false);
  let opts=$state<Options>({enabled:false,say:false,widget:true,shortcut:null,job:null,schedule:null});
  let time=$state('09:00');
  function use(rule:Rule|null){
    previous=rule?.id??null;
    opts=rule?{...rule.config}:{enabled:false,say:false,widget:true,shortcut:null,job:null,schedule:null};
    time=displayClock(opts.schedule?.minute??540);
  }
  async function load(){
    busy=true;error='';
    try{
      const row=await startCall<Rule|null>('get',{version});
      if(alive){use(row);loaded=true}
    }catch(e){if(alive)error=String(e)}
    finally{busy=false}
  }
  async function clear(){
    if(!previous||busy)return;
    if(!removing){removing=true;return}
    busy=true;error='';saved=false;
    try{
      await startCall<null>('forget',{version,rule:previous});
      if(!alive)return;
      use(null);open=false;
      await starts.read();
    }catch(e){if(alive)error=String(e)}
    finally{busy=removing=false}
  }
  function toggle(){
    removing=false;
    open=!open;
    if(open&&!loaded)void load();
    if(!open)finish();
  }
  async function apply(){
    if(!loaded||capturing||busy||removing)return;
    error='';saved=false;
    if(opts.schedule){
      const minute=decodeClock(time);
      if(minute===null||!opts.schedule.days){error='format';return}
      opts.schedule.minute=minute;
    }
    busy=true;
    try{
      const rule=await startCall<Rule>('save',{version,previous,config:$state.snapshot(opts)});
      if(!alive)return;
      use(rule);saved=true;
      await starts.read();
    }catch(e){if(alive){error=String(e);if(e==='stale')loaded=false}}
    finally{busy=false}
  }
  function key(e:KeyboardEvent){
    if(!capturing)return;
    e.preventDefault();e.stopImmediatePropagation();
    if(e.code==='Escape'){finish();return}
    const value=shortcut(e);
    if(!value)return;
    opts.shortcut=value;saved=false;
    finish();
  }
  function finish(){
    if(!capturing)return;
    record++;capturing=false;
    window.clearTimeout(timer);
    window.removeEventListener('keydown',key,true);
    void invoke('hotkeys_pause',{paused:false}).catch(()=>{});
  }
  async function begin(){
    if(capturing){finish();return}
    const id=++record;
    saved=false;error='';capturing=true;
    timer=window.setTimeout(finish,15000);
    try{
      await invoke('hotkeys_pause',{paused:true});
      if(alive&&id===record)window.addEventListener('keydown',key,true);
    }catch{if(id===record){error='blocked';finish()}}
  }
  onMount(()=>{window.addEventListener('blur',finish)});
  onDestroy(()=>{alive=false;finish();window.removeEventListener('blur',finish)});
</script>

<div class="triggers stack" class:expanded={open}>
  <button class="plain row" data-start-toggle aria-expanded={open} onclick={toggle}>
    <Icon name="clock-3" size={16}/><b>{label('title')}</b>
    {#if live}
      <span class="count">{label('on')}</span>
      {#if live.config.shortcut}<small>{live.config.shortcut}</small>{/if}
      {#if live.config.schedule}<small>{displayClock(live.config.schedule.minute)}</small>{/if}
      {#if taken}<Icon name="alert" size={15}/>{/if}
    {:else}<small>{label('off')}</small>{/if}
    <span class="expand"></span><Icon name={open?'chevron-down':'chevron-right'} size={15}/>
  </button>
  {#if open}
    <form data-start-options class="stack" oninput={()=>saved=false} onsubmit={e=>{e.preventDefault();void apply()}}>
      {#if loaded}
        <label class="bar"><input type="checkbox" data-start-enabled bind:checked={opts.enabled}/><b>{label('enabled')} · v{version.revision}</b></label>
        <div class="columns">
          <div class="entry stack">
            <div>
              <label class="bar"><input type="checkbox" data-start-say disabled={!phrase} bind:checked={opts.say}/>{label('say')}</label>
              <small>{phrase?label('sayWhat')+' '+phrase:label('phrase')}</small>
            </div>
            <label class="bar"><input type="checkbox" data-start-widget bind:checked={opts.widget}/>{label('widget')}</label>
            <div class="bar">
              <button type="button" data-start-key aria-pressed={capturing} onclick={begin}>
                <Icon name="zap" size={15}/>{capturing?label('listening'):opts.shortcut||label('assign')}
              </button>
              {#if opts.shortcut&&!capturing}
                <button type="button" title={label('remove')} aria-label={label('remove')} onclick={()=>{opts.shortcut=null;saved=false}}><Icon name="x" size={14}/></button>
              {/if}
            </div>
            {#if taken}<span role="alert" class="warn">{label('conflict')}</span>{/if}
          </div>
          <div class="entry stack">
            <label>{label('job')}
              <select data-start-event bind:value={opts.job}>
                <option value={null}>{label('none')}</option>
                <option value="finished">{label('finished')}</option>
                <option value="failed">{label('failed')}</option>
              </select>
            </label>
            <div class="bar">
              <label class="bar flex1">
                <input type="checkbox" data-start-schedule checked={!!opts.schedule}
                  onchange={e=>opts.schedule=e.currentTarget.checked?{days:31,minute:540}:null}/>{label('time')}
              </label>
              {#if opts.schedule}<input type="time" aria-label={label('local')} data-start-time required bind:value={time}/>{/if}
            </div>
            {#if opts.schedule}
              <div class="week" role="group" aria-label={label('days')}>
                {#each days as day,i}
                  <button type="button" data-start-day={i} aria-pressed={!!(opts.schedule.days&(1<<i))}
                    onclick={()=>{if(opts.schedule)opts.schedule.days^=(1<<i);saved=false}}>{day}</button>
                {/each}
              </div>
              <small>{label('local')}</small>
            {/if}
          </div>
        </div>
        <span class="hint">{label('notice')}</span>
        <div class="bar">
          <small class="flex1">{label('limit')}</small>
          {#if previous}
            <button type="button" class:danger={removing} data-start-forget onclick={clear} disabled={busy||capturing}>{label(removing?'confirm':'forget')}</button>
          {/if}
          {#if saved}<span role="status" data-start-saved class="good">{label('saved')}</span>{/if}
          {#if removing}
            <button type="button" onclick={()=>removing=false}>{w('cancel')}</button>
          {:else}
            <button class="primary" data-start-save type="submit" disabled={busy||capturing}><Icon name="check"/>{label('save')}</button>
          {/if}
        </div>
      {/if}
      {#if error}
        <div class="bar warn" role="alert"><span class="flex1">{label('err.'+error)}</span>
          {#if !loaded}<button type="button" onclick={load}><Icon name="refresh-cw"/>{w('readRun')}</button>{/if}
        </div>
      {/if}
    </form>
  {/if}
</div>

<style>
  .triggers{border-radius:14px;background:var(--surface);border:1px solid var(--line);color:var(--ink2)}
  .triggers.expanded{background:var(--panel)}
  .row{flex-wrap:wrap;width:100%}
  .expand{flex:1}
  .columns{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(286px,100%),1fr));gap:12px}
  form{padding:0 13px 14px}
  .triggers .columns .entry{background:var(--surface)}
  .triggers label.bar{display:flex;align-items:center;gap:8px;cursor:pointer}
  .triggers input[type=checkbox]{width:16px;height:16px;margin:0}
  .triggers input[type=time]{color-scheme:dark}
  .entry small{display:block;margin:6px 0 0 24px}
  .week{display:grid;grid-template-columns:repeat(7,1fr);gap:4px}
  .triggers .week button{padding:3px;min-height:33px;text-transform:capitalize}
  .triggers .week button[aria-pressed=true]{background:rgba(var(--v-rgb),.19);color:var(--ink-v)}
</style>

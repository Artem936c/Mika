<script lang="ts">
  import {onMount,onDestroy} from 'svelte';
  import {invoke} from '@tauri-apps/api/core';
  import {request,receipt,parseInstruction,type InstructionPreview,type TelegramPath,type Receipt} from './telegram';
  import {introRu as intro,exampleRu as example} from '../../locales/flow-language';
  import type {Version} from './model';
  import {t,type MessageKey} from '../i18n';
  import Icon from '../Icon.svelte';
  import VoiceNoteCard from '../VoiceNoteCard.svelte';

  let {version,path}:{version:Version;path:TelegramPath}=$props();
  let contact=$state(''),phrase=$state(''),original=$state('');
  let ticket=$state(''),busy=$state(false),spent=$state(false);
  let report=$state.raw<Receipt|null>(null);
  let error=$state(''),live=true;
  let mic=$state<'idle'|'live'|'waiting'>('idle'),token=0;
  const input=$derived(request(path,contact,phrase,original));
  const locked=$derived(!ticket||busy||mic!=='idle'||spent);
  // When re-dictation fails, preserve edits for recovery but make an old
  // message unusable until the user edits the field or dictates again.
  let retryVoice=$state(false);
  function voiceFailed(){
    retryVoice=true;
    error='mic';
  }
  function revised(){
    retryVoice=false;
    error='';
  }
  let seen=$state.raw<{ticket:string;source:string;preview:InstructionPreview}|null>(null);
  const parsed=$derived(seen&&seen.ticket===ticket&&seen.source===original&&!locked?seen.preview:null);
  const ready=$derived(!locked&&!retryVoice&&!!input&&(!path.send||!!parsed));

  // A preview has no handle to a Telegram account. An edit immediately
  // invalidates it, including when an older parse is still in flight.
  $effect(()=>{
    const source=original,current=ticket;
    seen=null;
    if(!path.send||!current||locked||retryVoice)return;
    error='';
    if(!source.trim())return;
    let fresh=true;
    const timer=window.setTimeout(async()=>{
      try{
        const value=await invoke<unknown>('telegram_preview',{ticket:current,original:source});
        if(!live||!fresh||current!==ticket||source!==original)return;
        const preview=parseInstruction(value,version);
        if(!preview){error='input';return}
        seen={ticket:current,source,preview};
      }catch(e){
        if(live&&fresh&&current===ticket&&source===original)error=message(e);
      }
    },260);
    return ()=>{fresh=false;window.clearTimeout(timer)};
  });
  const done=$derived(report&&['draft','sent','verified'].includes(report.status));
  const release=(id:string)=>invoke<void>('telegram_close',{ticket:id}).catch(()=>{});
  function message(e:unknown){
    return ['busy','blocked','stale','input','stopped','mic'].includes(String(e))?String(e):'unknown';
  }
  function cancelMic(){
    if(mic!=='idle')void invoke('flow_dictate',{token,action:'cancel'}).catch(()=>{});
    token++;mic='idle';
  }
  function stop(){
    cancelMic();
    if(ticket)void release(ticket);
    ticket='';busy=false;spent=true;error='stopped';
    contact=phrase=original='';
  }
  onMount(()=>{
    // A handle reserves no window and never starts navigation.
    void invoke<string>('telegram_open',{version}).then(id=>{
      if(live)ticket=id;else void release(id);
    }).catch(e=>{if(live){error=message(e);spent=true}});
  });
  onDestroy(()=>{
    live=false;
    cancelMic();
    if(ticket)void release(ticket);
  });

  async function dictate(){
    if(!live||busy||spent||!ticket||mic==='waiting')return;
    if(mic==='live'){
      mic='waiting';
      try{await invoke('flow_dictate',{token,action:'finish'})}
      catch{cancelMic();voiceFailed()}
      return;
    }
    revised();
    const seq=token=Math.max(Date.now(),token+1);
    mic='live';
    try{
      const heard=await invoke<string|null>('flow_dictate',{token:seq,action:'start'});
      if(!live||seq!==token)return;
      if(!heard?.trim()||Array.from(heard).length>(path.send?1200:640)){voiceFailed();return}
      // Nothing can be submitted by a recognition callback.
      if(path.send)original=heard;
      else phrase=heard;
    }catch{if(live&&seq===token)voiceFailed()}
    finally{if(live&&seq===token)mic='idle'}
  }

  async function run(){
    if(!ready||!input)return;
    busy=true;error='';
    const current=ticket;
    try{
      const value=await invoke<unknown>('telegram_execute',{ticket:current,input});
      if(!live||current!==ticket)return;
      report=receipt(value,version,path);
      if(!report)error='unknown';
      spent=true;
    }catch(e){
      if(!live||current!==ticket)return;
      error=message(e);spent=error!=='input';
    }finally{
      if(live&&current===ticket){
        busy=false;
        if(spent){contact=phrase=original='';ticket='';void release(current)}
      }
    }
  }
</script>

<div class="stack telegram" data-telegram-command={path.scroll}>
  <div class="bar">
    <span class="tg-symbol"><Icon name="chats" size={21}/></span>
    <div class="stack title flex1">
      <h2>Telegram Desktop</h2>
      <small>{t('telegramFlow.limit',{moves:path.limit,seconds:path.seconds})}</small>
    </div>
    <span class="tag">{t('telegramFlow.approach')}</span>
  </div>
  {#if report}
    <div class="entry stack" data-telegram-result={report.status} role="status">
      <div class="bar">
        <span class:good={done} class:warn={!done}><Icon name={done?'circle-check':'alert'}/></span>
        <b class="flex1">{t(('telegramFlow.result.'+report.status) as MessageKey)}</b>
        <small>{t('telegramFlow.counts',{used:report.scrolls,limit:path.limit})}</small>
      </div>
      {#if report.message&&!['draft','sent','verified'].includes(report.status)}
        <div class="hint">{report.message}</div>
      {/if}
      {#if report.note}
        <div class="preview" data-telegram-recording>
          <VoiceNoteCard origin={report.note}/>
        </div>
      {/if}
      <small>{t('telegramFlow.next')}</small>
    </div>
  {:else if busy}
    <div class="bar entry" role="status">
      <Icon name="activity"/>
      <span class="flex1">{t('telegramFlow.working')}</span>
      <button data-telegram-stop class="danger" onclick={stop}><Icon name="square"/>{t('telegramFlow.stop')} · Esc × 2</button>
    </div>
  {:else if !spent&&!ticket}
    <div role="status">{t('telegramFlow.opening')}</div>
  {:else if !spent}
    <span class="hint">{t('telegramFlow.verify')}</span>
    {#if path.send}
      <div class="entry stack">
        <label class="stack">
          <b>{t('telegramFlow.sendTitle')}</b>
          <span>{t('telegramFlow.instruction')}</span>
          <textarea data-telegram-owner rows="4" maxlength="1200" autocomplete="off" spellcheck="false"
            placeholder={t('telegramFlow.sendHint')} bind:value={original} oninput={revised} disabled={locked}></textarea>
        </label>
        {#if parsed}
          <div class="parsed" data-telegram-preview>
            <div class="parsed-who"><Icon name="chats" size={15}/><b>{parsed.contact}</b></div>
            <div class="parsed-body">{parsed.phrase}</div>
            <small>{t('telegramFlow.beforeMatch')}</small>
          </div>
        {:else if !error&&original.trim()&&mic==='idle'}
          <small>{t('telegramFlow.reading')}</small>
        {/if}
        <details>
          <summary>{t('telegramFlow.explain')}</summary>
          <p lang="ru">{example}</p>
          <p>{t('telegramFlow.marker')}</p>
        </details>
      </div>
    {:else}
      <div class="fields">
        <label class="entry stack">
          <span class="bar"><span class="tinyid">{path.scroll}</span><b>{t('telegramFlow.contact')}</b></span>
          <input data-telegram-contact maxlength="90" autocomplete="off" spellcheck="false"
            placeholder={t('telegramFlow.contactHint')} bind:value={contact} disabled={locked}/>
        </label>
        {#if path.voice}
          <div class="entry stack">
            <label class="stack">
              <span class="bar"><span class="tinyid">{path.voice}</span><b>{t('telegramFlow.body')}</b></span>
              <textarea data-telegram-body rows="3" maxlength="640" autocomplete="off" spellcheck="false"
                placeholder={t('telegramFlow.bodyHint')} bind:value={phrase} oninput={revised} disabled={locked}></textarea>
            </label>
            <div class="bar">
              <button data-telegram-intro disabled={locked} onclick={()=>{revised();phrase=intro}}>
                <Icon name="audio-lines"/>{t('telegramFlow.demo')}
              </button>
              <small>{Array.from(phrase).length} / 640</small>
            </div>
          </div>
        {/if}
      </div>
    {/if}
    {#if path.voice&&!path.send}<span class="good">{t('telegramFlow.draftInfo')}</span>{/if}
    <div class="bar actions">
      {#if path.voice}
        <button data-telegram-mic disabled={mic==='waiting'} class:danger={mic==='live'} onclick={dictate}>
          <Icon name={mic==='idle'?'mic':'square'}/>{t(mic==='idle'?'telegramFlow.dictate':'telegramFlow.finish')}
        </button>
      {/if}
      <span class="flex1"></span>
      <button data-telegram-run class="primary" disabled={!ready} onclick={run}>
        <Icon name={path.send?'arrow-right':path.voice?'audio-lines':'play'}/>
        {t(path.send?'telegramFlow.execute':path.voice?'telegramFlow.prepare':'telegramFlow.find')}
      </button>
    </div>
    <small>{t('telegramFlow.noSave')}</small>
  {/if}
  {#if error}
    <div role="alert" class="bar warn" data-telegram-error={error}>
      <Icon name="alert"/><span>{t(('telegramFlow.err.'+error) as MessageKey)}</span>
    </div>
  {/if}
</div>

<style>
  .telegram{gap:14px}
  .fields{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(284px,100%),1fr));gap:12px}
  .tg-symbol{display:inline-flex;background:rgb(73 180 251/.12);color:#74c6fa;padding:11px;border-radius:13px}
  .telegram .entry{min-width:0;align-content:start;line-height:1.55;background-color:var(--panel)}
  .telegram .title{gap:3px}
  .telegram textarea,.telegram input{width:100%;line-height:1.5}
  .telegram textarea{resize:vertical;max-height:42vh}
  .telegram .actions{padding-top:6px}
  details{font-size:13px;color:var(--ink2)}
  summary{cursor:pointer;color:var(--ink-v)}
  .parsed{display:grid;gap:7px;padding:12px 14px;background:rgb(142 128 226/.08);border:1px solid rgb(168 147 235/.25);border-radius:12px;overflow-wrap:anywhere}
  .parsed-who{display:flex;gap:8px;align-items:center;color:var(--ink-v)}
  .parsed-body{white-space:pre-wrap}
  .preview{min-width:0;max-width:100%}
</style>

<script lang="ts">
  import { onDestroy } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import Icon from './lib/Icon.svelte';
  import { t } from './lib/i18n';
  import { frameUrl, HEAD_CROP } from './lib/avatar';

  type Stage = 'idle'|'scrolling'|'paused'|'waiting'|'passed'|'failed'|'cancelled'|'finished';
  type Report = {
    key:number; phase: Stage; count:number; stopped_at:number|null; escaped:boolean; synthetic_ignored:boolean; reply_denied:boolean; shared:boolean;
  };
  let report=$state.raw<Report|null>(null);
  let shared=$state(false);
  let busy=$state(false);
  let error=$state('');
  let timer:ReturnType<typeof setTimeout>|undefined;
  let revision=0;
  let closed=false;
  const stage=$derived(report?.phase ?? 'idle');
  const live=$derived(stage==='scrolling'||stage==='paused'||stage==='waiting');
  const offset=$derived(report?.count ?? 0);
  const key=$derived(report?.key ?? 0);
  const checks=$derived([
    {label:t('lab.injected'),done: report?.synthetic_ignored},
    {label:t('lab.physical'),done: report?.escaped},
    {label:t('lab.denied'),done: report?.reply_denied}
  ]);
  const face=$derived(frameUrl(stage==='passed'?'joy':stage==='waiting'?'think':stage==='paused'?'surprise':stage==='failed'?'worry':'neutral'));
  const crop=`width:${100/HEAD_CROP.w}%;left:${-100*HEAD_CROP.x/HEAD_CROP.w}%;top:${-400*HEAD_CROP.y/3/HEAD_CROP.w}%`;
  const practiceNames = ['lab.name0', 'lab.name1', 'lab.name2', 'lab.name3', 'lab.name4', 'lab.name5', 'lab.name6', 'lab.name7', 'lab.name8', 'lab.name9', 'lab.name10', 'lab.name11', 'lab.name12', 'lab.name13', 'lab.name14', 'lab.name15'] as const;
  const samples = ['lab.line0', 'lab.line1', 'lab.line2', 'lab.line3', 'lab.line4', 'lab.line5', 'lab.line6', 'lab.line7', 'lab.line8', 'lab.line9', 'lab.line10', 'lab.line11', 'lab.line12', 'lab.line13', 'lab.line14', 'lab.line15'] as const;
  const rows=$derived(Array.from({length:56},(_,i)=>{
    const name=t(i===2||i===12?'lab.twin':practiceNames[(i*5+Math.floor(i/16))%16]);
    return {name,initials:name.split(' ').map(p=>p[0]).join(''),sample:t(samples[i%16]),time:`${18-Math.floor((i+4)/6)}:${String(55-((i+4)%6)*9).padStart(2,'0')}`};
  }));

  async function command(action:'start'|'read'|'cancel'|'resume'){
    clearTimeout(timer);
    const id=++revision;
    let received=false;
    busy=action!=='read';
    if (action!=='read') error='';
    try {
      const next=await invoke<Report>('control_lab',{action,key,shared});
      if (closed||id!==revision)return;
      if(next.phase!=='paused') error='';
      report=next;
      received=true;
    }catch(e){
      if (id===revision&&!closed) error=String(e);
    }finally{
      if(id===revision&&!closed) {
        busy=false;
        if(live && (received || action==='resume')) timer=setTimeout(()=>command('read'),90);
      }
    }
  }

  onDestroy(()=>{
    closed=true;
    clearTimeout(timer);
  });
</script>

<main data-phase={stage}>
  <header><div class="face"><img src={face} alt="" style={crop}/></div>
    <strong>{t('lab.eyebrow')}</strong>
    <span class="mode"><Icon name="shield" size={15}/>{t('lab.simulation')}</span>
  </header>
  <section class="intro" role="status">
    <div>
      <h1>{t(`lab.${stage}`)}</h1>
      <p>{t(`lab.${stage}_help`,{n:report?.stopped_at ?? offset})}</p>
    </div>
    <div class="gesture" aria-hidden="true">
      <kbd>Esc</kbd><span>+</span><kbd>Esc</kbd>
    </div>
  </section>
  <div class="layout">
    <section class="chats">
      <h2><Icon name="chats" size={17}/>{t('lab.list')}<small>{rows.length}</small></h2>
      <div class="list" aria-hidden="true"><div class="track" style:--offset={offset}>
        {#each rows as r,i (i)}
          <div class="person" class:current={offset===i && stage!=='idle'}>
            <span class="initials sh-{i%5}">{r.initials}</span>
            <div><strong>{r.name}</strong><p>{r.sample}</p></div>
            <time>{r.time}</time>
          </div>
        {/each}
      </div></div>
    </section>
    <section class="status">
      <div class="totals">
        <div><h2>{t('lab.counter')}</h2><output aria-live="off">{String(offset).padStart(2,'0')}</output></div>
        {#if report?.stopped_at!=null}
          <div class="frozen"><h2>{t('lab.before')}</h2><strong>{String(report.stopped_at).padStart(2,'0')}</strong></div>
        {/if}
      </div>
      <ul class="proof" aria-label={t('lab.evidence')}>
        {#each checks as c}
          <li class:ok={c.done}>
            <span aria-label={c.done?t('lab.verified'):t('lab.pending')} role="img">{#if c.done}<Icon name="check" size={13}/>{/if}</span>
            {c.label}
          </li>
        {/each}
      </ul>
      <div class="controls">
        {#if error}<p class="err" role="alert">{error}</p>{/if}
        {#if !live}
          <label><input type="checkbox" bind:checked={shared} disabled={busy}/>{t('lab.input')}</label>
          <button class="bt pri" onclick={()=>command('start')} disabled={busy}>{stage==='idle'?t('lab.start'):t('lab.repeat')}</button>
        {:else}
          {#if stage==='paused'}
            <button class="bt pri" onclick={()=>command('resume')} disabled={busy}>{t('lab.resume')}</button>
          {/if}
          <button class="bt" onclick={()=>command('cancel')} disabled={busy}><Icon name="stop" size={16}/>{t('lab.stop')}</button>
        {/if}
      </div>
    </section>
  </div>
  <footer>{t('lab.local')}</footer>
</main>

<style>
  main { box-sizing:border-box; height:100%; display:flex; flex-direction:column; padding:24px 30px 16px; gap:20px;
    background:radial-gradient(95% 85% at 98% -20%,rgba(var(--v-rgb),.17),transparent 80%),var(--panel);
    --unit: 63px; overflow:auto; }
  header,.mode,.intro,.gesture,h2,.person,.totals,.proof li,label {display:flex;align-items:center}
  header {gap:12px;font-size:15px;flex:none}
  .face {position:relative;width:43px;height:43px;border-radius:50%;overflow:hidden;background:linear-gradient(150deg,var(--p),var(--v));box-shadow:0 0 0 2px rgba(var(--v-rgb),.25)}
  img{position:absolute;pointer-events:none}
  .mode{margin-left:auto;gap:6px;color:var(--ink-v); font-size:12px}
  .intro{justify-content:space-between;gap:18px;min-height:83px}
  h1,h2,p,.proof{margin:0}
  h1{font-size:clamp(21px,3.2vw,29px);font-weight:800;letter-spacing:-.035em;line-height:1.23}
  .intro p{color:var(--ink2);font-size:14px;margin-top:7px;max-width:490px}
  .gesture{gap:12px;font-size:19px;color:var(--mute);padding:0 9px}
  kbd{font:700 17px 'Manrope Variable', sans-serif;display:grid;place-items:center;width:65px;height:49px;background:rgba(var(--v-rgb),.15);
    color:var(--ink-v);border:1px solid rgba(var(--v-rgb),.55); border-radius:11px;box-shadow:0 4px 0 rgba(var(--v-rgb),.44)}
  [data-phase="passed"] kbd,[data-phase="waiting"] kbd{color:var(--ok);border-color:currentColor;background:color-mix(in srgb,var(--ok) 10%, transparent);box-shadow:0 4px 0 color-mix(in srgb,var(--ok) 50%, transparent)}
  .layout {display:grid;grid-template-columns:minmax(0,1.2fr) minmax(300px,1fr);gap:16px; flex:1; min-height:291px}
  .chats,.status{border-radius:18px;border:1px solid var(--line);background:var(--raised);min-width:0;overflow:hidden;display:flex;flex-direction:column}
  .chats h2{gap:9px;border-bottom:1px solid var(--line);padding:14px 17px}
  h2{font-size:13px;font-weight:700;color:var(--ink2)}
  small{font:500 12px var(--mono);margin-left:auto;color:var(--mute)}
  .list{flex:1;min-height:0;overflow:hidden;position:relative;mask-image:linear-gradient(black 86%,transparent)}
  .track{position:absolute;inset:0;transform:translateY(calc(-1 * var(--unit) * var(--offset)))}
  [data-phase="scrolling"] .track{transition:transform .2s ease-out}
  .person{box-sizing:border-box;height:var(--unit);gap:12px;padding:6px 17px;border-bottom:1px solid var(--line)}
  .current{background:rgba(var(--v-rgb),.115);box-shadow:inset 3px 0 var(--v)}
  .initials {display:grid;place-items:center;flex:none;width:38px;height:38px;font-size:12px;color:#fff;border-radius:50%;font-weight:700}
  .sh-0 {background:#7052ac}.sh-1{background:#316e8c}.sh-2{background:#b4596f}.sh-3{background:#287266}.sh-4{background:#97623c}
  .person div{min-width:0;flex:1}
  .person p,.person strong{display:block;white-space:nowrap;text-overflow:ellipsis;overflow:hidden}
  .person p{color:var(--mute);font-size:12px;margin-top:2px}
  time{font-size:11px;color:var(--mute);font-variant-numeric:tabular-nums}
  .status{padding:20px 22px;gap:15px}
  .totals{gap:28px}
  output,.frozen strong{display:block;font:700 42px/1.2 'Manrope Variable',sans-serif;font-variant-numeric:tabular-nums;color:var(--ink);letter-spacing:-.04em}
  .frozen strong{color:var(--ok)}
  .proof{display:grid;gap:10px;padding:16px 0 0;border-top:1px solid var(--line);list-style:none}
  .proof li{gap:10px;color:var(--ink2);font-size:13px}
  .proof span{box-sizing:border-box;display:grid;place-items:center;width:17px;height:17px;border-radius:50%;border:1px solid var(--line2);background:var(--panel)}
  .proof .ok span{color:var(--panel);background:var(--ok)}
  .proof .ok :global(svg){stroke-width:3}
  .controls{margin-top:auto;display:grid;gap:12px}
  label{gap:9px;font-size:13px;color:var(--ink2);cursor:pointer}
  input{color-scheme:dark;accent-color:var(--v);width:16px;height:16px;margin:0}
  button.bt{box-sizing:border-box;display:flex;align-items:center;justify-content:center;gap:8px;width:100%;height:43px;border-radius:11px;}
  .err{color:var(--bad-ink);font-size:12px}
  footer{text-align:center;font-size:12px;color:var(--mute)}
  @media (max-height:555px),(max-width:690px){
    main{padding:14px 16px 10px;gap:10px;--unit:54px}
    .intro{min-height:72px;gap:10px}
    .intro p{margin-top:4px;font-size:12px}
    .gesture{padding:0;gap:6px}
    kbd{width:45px;height:35px;font-size:14px}
    .layout{grid-template-columns:minmax(0,1fr) minmax(245px,1fr);gap:10px;min-height:263px}
    .person,.chats h2{padding:7px 10px;gap:8px}
    .initials,.face{width:33px;height:33px}
    .status{padding:12px 13px;gap:10px}
    .proof{gap:8px;padding-top:10px}
    .proof li,label{font-size:12px;gap:7px}
    button.bt{height:36px}
    .controls{gap:8px}
    .totals{gap:12px}
    .totals h2{font-size:12px}
    output,.frozen strong{font-size:33px}
    .err{font-size:11px}
  }
  @media (prefers-reduced-motion: reduce){[data-phase="scrolling"] .track{transition:none}}
</style>

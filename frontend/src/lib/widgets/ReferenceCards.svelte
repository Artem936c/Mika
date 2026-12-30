<script lang="ts">
  import Sheet from './Sheet.svelte';
  import Icon from '../Icon.svelte';
  import {t} from '../i18n';
  import {reference as ref} from './reference.svelte';
  import {planner} from './planner.svelte';
  import {weatherWarning,rateWarning,quoteLine,signal,when,reading,formatMoney,type Place} from './reference';
  import type {Projection} from './catalog';

  let {kind,info,configure}:{kind:'weather'|'rates';info:Projection;configure:()=>void}=$props();
  let open=$state(false);
  let date=$state(''),hour=$state(20),name=$state(''),place=$state<Place|null>(null);
  let editing=$state(false),options=$state(false);
  let amount=$state(''),months=$state(1);
  let result=$state<{basis:string;sum:string}|null>(null);
  const v=$derived(ref.value), now=$derived(planner.now), weather=$derived(kind==='weather');
  const f=$derived(v?.forecast),r=$derived(v?.rates),q=$derived(r?.quotes[ref.code]);
  const blocked=$derived(!v?.enabled||!ref.online);
  const warning=$derived(v?(weather?weatherWarning:rateWarning)(v,now,ref.online):null);
  const basis=$derived(JSON.stringify([amount,months,ref.code,r?.received,q?.value,q?.nominal]));
  const shown=$derived(result&&basis===result.basis?result.sum:'');
  const pad=(n:number)=>String(n).padStart(2,'0');
  const clock=(timeZone:string|undefined,ts:number)=>{
    const parts=new Intl.DateTimeFormat('en-GB',{year:'numeric',month:'2-digit',day:'2-digit',
      hour:'2-digit',hourCycle:'h23',timeZone}).formatToParts(ts*1000);
    const part=(s:string)=>parts.find(p=>p.type===s)?.value;
    return {date:part('year')+'-'+part('month')+'-'+part('day'),hour:Number(part('hour'))};
  };
  function choose(c:Place){
    place=c; name=c.label.split(',')[0];options=false;editing=false;
    const local=clock(c.timezone,now+3600);
    date=local.date;hour=local.hour;
  }
  function show(){
    open=true;
    ref.error=null;
    options=editing=false;
    date=f?.local.slice(0,10)??clock(undefined,now+3600).date;
    hour=f?Number(f.local.slice(11,13)):20;
    place=f?.city??null;
    name=place?.label.split(',')[0]??'';
    if(!v)void ref.ask({action:'read'});
  }
  async function lookup(){
    place=null;options=false;
    const response=await ref.ask({action:'cities',name:name.trim()});
    if(response&&open){
      if(response.cities.length===1)choose(response.cities[0]);
      else options=true;
    }
  }
  async function calculate(){
    if(!r)return;
    const at=basis;
    result=null;
    const response=await ref.ask({action:'calculate',amount:amount.trim(),months,code:ref.code,date:r.date});
    if(response?.rubles&&open&&basis===at)result={basis:at,sum:response.rubles};
  }
</script>

<div class="mini">
  {#if info.status==='live'}
    <strong>{info.headline}</strong>
    <span>{info.lines.slice(0,2).join(' · ')}</span>
  {:else}
    <span>{t(weather?'live.weather':'live.money')}</span>
  {/if}
  <button class="open" data-reference={kind} onclick={show}>{t(info.status==='live'?'live.open':weather?'live.picker':'live.rates')} <Icon name="arrow-right" size={14}/></button>
</div>
{#if open}
  <Sheet title={t(weather?'live.weather':'live.money')} onclose={()=>{open=false;ref.error=null}} wide={true}>
    <section class="reference" class:rates={!weather} aria-busy={ref.busy}>
      {#if !ref.online}
        <p class="warn" data-offline><Icon name="wifi-off" size={17}/>{t('live.noNetwork')}</p>
      {:else if v&&!v.enabled}
        <p class="warn">{t('live.disabled')}<button onclick={()=>{open=false;configure()}}>{t('board.change')}</button></p>
      {/if}
      {#if ref.error}<p role="alert" class="warn">{t(ref.error)}</p>{/if}
      {#if weather}
        <div class="pair">
          <div class="fields">
            <form onsubmit={e=>{e.preventDefault();if(!ref.busy&&!blocked)void lookup()}}>
              <label>{t('live.place')}
                <div class="search">
                  <input data-city data-start disabled={ref.busy} type="text" maxlength="72" bind:value={name} placeholder={t('live.where')} oninput={()=>{place=null;options=false;editing=true}}/>
                  <button type="submit" title={t('live.find')} aria-label={t('live.find')} data-lookup disabled={ref.busy||blocked||name.trim().length<2}><Icon name="search" size={18}/></button>
                </div>
              </label>
            </form>
            {#if options&&v}
              <div class="cities">
                <small>{t('live.picker')}</small>
                {#each v.cities as c}
                  <button data-city-option onclick={()=>choose(c)} disabled={ref.busy}>{c.label} <Icon name="arrow-right" size={14}/></button>
                {/each}
              </div>
            {:else if place}
              <small class="confirmed"><Icon name="check" size={15}/>{place.label}</small>
            {:else if editing}
              <button class="alt" disabled={ref.busy||blocked||name.trim().length<2} onclick={lookup}>{t('live.find')}</button>
            {/if}
            <div class="row">
              <label>{t('live.day')}<input type="date" bind:value={date} disabled={ref.busy||!place}/></label>
              <label>{t('live.depart')}
                <select data-hour bind:value={hour} disabled={ref.busy||!place}>
                  {#each Array(24) as _,h}<option value={h}>{pad(h)}:00</option>{/each}
                </select>
              </label>
            </div>
            <button class="main" data-forecast disabled={!place||!date||ref.busy||blocked} onclick={()=>place&&ref.ask({action:'forecast',city:place.id,date,hour})}>
              <Icon name="cloud-sun" size={17}/>{t(ref.busy?'live.working':'live.fetch')}
            </button>
            <small>{t('live.info')}</small>
          </div>
          {#if f&&v}
            <div class="detail" data-weather-details>
              <div class="title"><b>{f.city.label}</b><small>{f.local.replace('T',' · ')} – {pad((Number(f.local.slice(11,13))+1)%24)}:00</small></div>
              <div class="measure">
                <strong>{reading(f.temperature,' °C')}</strong>
                <svg viewBox="0 0 82 58" width="82" height="58" fill="none" aria-hidden="true">
                  <circle cx="52" cy="18" r="13" fill="#ffce72"/>
                  <path d="M15 41a11 11 0 0 1 0-22C23-4 52 6 51 24A9 9 0 0 1 55 41Z" fill="#b9dcff" stroke="#eaf6ff" stroke-width="1.4"/>
                  {#if (f.precipitation??0)>=50}
                    <path d="M19 47l-4 7m18-7-4 7m18-7-4 7" stroke="#84bdff" stroke-width="3.7" stroke-linecap="round"/>
                  {/if}
                </svg>
              </div>
              <dl>
                <div><dt>{t('live.wind')}</dt><dd>{f.wind===null?'—':t('live.speed',{n:reading(f.wind,'')})}</dd></div>
                <div><dt>{t('live.rain')}</dt><dd>{reading(f.precipitation,'%')}</dd></div>
              </dl>
              {#if f.precipitation!==null}<progress value={f.precipitation} max="100"></progress>{/if}
              {#if warning}<b class="stale">{t(warning)}</b>
              {:else}<b>{t(f.precipitation===null?'live.noPrecip':f.precipitation>=50?'live.umbrella':'live.clear')}</b>{/if}
              <small>{when(now,f.received)} · Open-Meteo</small>
              {#if v.alert||signal(v,now,ref.online)}
                <button class="alt" data-alert aria-pressed={v.alert} disabled={ref.busy}
                  onclick={()=>ref.ask(v.alert?{action:'disarm'}:{action:'alert',city:f.city.id,start:f.start})}>
                  <Icon name={v.alert?'bell-off':'bell'} size={16}/>{t(v.alert?'live.armed':'live.arm')}
                </button>
              {:else if (f.precipitation??0)>=50}
                <small>{t(warning?'live.noFresh':'live.limit')}</small>
              {/if}
            </div>
          {:else}
            <div class="detail placeholder"><Icon name="cloud-sun" size={57}/><b>{t('live.picker')}</b><small>Open-Meteo · GeoNames</small></div>
          {/if}
        </div>
      {:else}
        <div class="pair">
          <div class="fields">
            <form onsubmit={e=>{e.preventDefault();if(!ref.busy)void calculate()}}>
              <label>{t('live.currency')}
                <select data-code data-start disabled={ref.busy||!r} bind:value={ref.code}>
                  {#each Object.keys(r?.quotes??{}) as code}<option value={code}>{code}</option>{/each}
                </select>
              </label>
              <div class="row">
                <label>{t('live.amount')}<input data-amount type="text" maxlength="14" inputmode="decimal" bind:value={amount} placeholder="10" disabled={ref.busy||!r}/></label>
                <label>{t('live.months')}<input data-months type="number" min="1" max="120" step="1" bind:value={months} disabled={ref.busy||!r}/></label>
              </div>
              {#if r}
                <button type="submit" data-calculate class="main" disabled={ref.busy||!amount||!months||!q}>{t('live.calc')}<Icon name="arrow-right" size={16}/></button>
              {/if}
            </form>
            <button class={r?'alt':'main'} data-rates disabled={ref.busy||blocked} onclick={()=>{result=null;void ref.ask({action:'rates'})}}>
              <Icon name="refresh-cw" size={15}/>{t(ref.busy?'live.working':r?'live.update':'live.rates')}
            </button>
            <small>{t('live.details')}</small>
          </div>
          <div class="detail" class:placeholder={!r}>
            {#if r&&q&&v}
              <div class="title"><b>{quoteLine(v,ref.code)}</b><small>{t('live.since',{date:r.date})} · {when(now,r.received)}</small></div>
              {#if warning}<b class="stale">{t(warning)}</b>{/if}
              {#if shown}
                <div data-formula class="answer">
                  <span>{t('live.result')}</span>
                  <strong>{formatMoney(shown)} ₽</strong>
                  <span>{amount} {ref.code} × {months} × {formatMoney(q.value)} ₽ / {q.nominal}</span>
                </div>
              {:else}
                <div class="quotes">
                  {#each Object.entries(r.quotes).filter(([code])=>['USD','EUR','CNY','KZT','GBP'].includes(code)).slice(0,4) as [code,item]}
                    <button onclick={()=>ref.code=code} disabled={ref.busy}><b>{item.nominal} {code}</b>{formatMoney(item.value)} ₽</button>
                  {/each}
                </div>
              {/if}
            {:else}<Icon name="wallet" size={48}/>{/if}
            <small>{t('live.source')}</small>
          </div>
        </div>
      {/if}
    </section>
  </Sheet>
{/if}

<style>
  .mini,.reference,.fields,form,.title,.cities,.detail,.answer,label,.quotes{display:flex;flex-direction:column;gap:13px;min-width:0}
  .mini{align-items:flex-start;margin:auto 0;gap:8px;line-height:1.45;overflow-wrap:anywhere;font-size:12.5px}
  .mini strong{font-size:clamp(15px,1.5vw,21px);color:var(--ink);line-height:1.25}
  .reference{color:var(--ink);padding-top:5px;container-type:inline-size;font-size:13px;--tone:#9cc9ff}
  .reference.rates{--tone:#8bdfc2}
  .pair{display:grid;grid-template-columns:1fr 1.15fr;gap:23px;align-items:stretch}
  .fields{justify-content:center;padding-block:3px}
  .row{display:grid;grid-template-columns:minmax(134px,3fr) minmax(88px,2fr);gap:10px}
  .reference label{font-size:12px;gap:7px;color:var(--sub);font-weight:570}
  button,input,select{font:inherit;min-width:0;border:1px solid var(--line2);background:rgba(255,255,255,.045);border-radius:10px;
    color:var(--ink);line-height:1.5;padding:9px 12px;cursor:pointer;outline-offset:2px}
  option{background:var(--raised)}
  button{display:flex;gap:8px;justify-content:center;align-items:center;font-size:12.5px;font-weight:570}
  button.open{color:var(--accent);border:0;background:none;padding:3px 0;font-size:12px}
  button:focus-visible,select:focus-visible,input:focus-visible{outline:2px solid var(--accent)}
  input{cursor:text;font-size:13px}
  :is(input,select):disabled,button:disabled{opacity:.5;cursor:default}
  button:hover:not(:disabled){background:var(--line)}
  button.main{background:var(--v-deep);color:var(--on-v);border-color:transparent}
  button.main:hover:not(:disabled){background:var(--v-mid)}
  .search,.confirmed,.warn,.measure{display:flex;gap:7px;align-items:center;min-width:0}
  .search input{flex:1}
  .search button{aspect-ratio:1;padding:10px}
  .confirmed{color:var(--tone)}
  .reference :global(svg){flex:none}
  .reference :is(p,b,small,span,strong,dd,dt,button){overflow-wrap:anywhere}
  small{color:var(--sub);font-size:11.8px;line-height:1.55}
  .cities,.quotes{gap:6px}
  .cities button,.quotes button{justify-content:space-between;text-align:left}
  .warn,.stale{color:#f6c57d}
  .warn{margin:0;background:#f1a55f10;border-radius:10px;padding:10px 13px;font-size:12px;line-height:1.4;justify-content:space-between}
  .detail{justify-content:center;gap:13px;background:radial-gradient(ellipse at right top,color-mix(in srgb,var(--tone) 13%,transparent),transparent 75%),var(--panel);
    border:1px solid color-mix(in srgb,var(--tone) 15%,transparent);padding:21px;border-radius:17px;color:var(--tone);line-height:1.38}
  .title{gap:4px;color:var(--ink);font-size:15px}
  .title b,.detail b{font-weight:585}
  .measure{justify-content:space-between}
  .measure strong,.answer strong{font-size:clamp(23px,4.8cqw,35px);font-weight:640;letter-spacing:-.04em;line-height:1.25}
  dl{margin:0;display:flex;justify-content:space-between;gap:9px;flex-wrap:wrap}
  dt,.answer span{font-size:12px;color:var(--sub)}
  dd{font-weight:590;font-variant-numeric:tabular-nums;margin:3px 0 0;color:var(--ink);font-size:17px}
  progress{accent-color:var(--tone);height:6px;width:100%;border-radius:4px;border:0;overflow:hidden}
  progress::-webkit-progress-bar{background:var(--line)}
  progress::-webkit-progress-value{background:var(--tone)}
  .answer{padding:18px 0;gap:9px;border-top:1px solid var(--line);border-bottom:1px solid var(--line)}
  .placeholder{align-items:center;text-align:center}
  .detail button[aria-pressed=true]{color:var(--tone);border:1px solid var(--tone)}
  @container(max-width:630px){.pair{grid-template-columns:minmax(0,1fr);gap:15px}.detail{padding:15px}.placeholder{display:none}}
</style>

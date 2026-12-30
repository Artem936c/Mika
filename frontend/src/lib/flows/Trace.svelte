<script lang="ts">
  import {onMount,onDestroy,untrack} from 'svelte';
  import {invoke} from '@tauri-apps/api/core';
  import {word as w} from './create';
  import {dateLocale} from '../i18n';
  import Icon from '../Icon.svelte';
  import RunDesk from './RunDesk.svelte';
  import {papers} from '../papers/session.svelte';
  import {w as doc} from '../papers/paper';
  import {studio as s,title} from './studio.svelte';
  import {starts} from './starts.svelte';
  import {sameVersion,displayClock} from './starts';
  import type {Version} from './model';

  type Job={remote?:boolean;id:number;title:string;mark?:{run:string};state:string};
  type Data={kind:'sum';value:string;count:number}|{kind:'text';value:string}|{kind:'condition';yes:boolean}|
    {kind:'joined';count:number}|{kind:'build';id:number;state:string;passed:number|null;failed:number|null;events:number;omitted:number}|
    {kind:'shown'|'timeout'|'ready'|'failed'};
  type Report={ok:boolean;steps:{address:string;version:Version|null;success:boolean;data:Data}[]};
  import RunSelection from './RunSelection.svelte';
  import RunTelegram from './RunTelegram.svelte';
  let {report,selection}:{report:()=>void;selection:import('../selection').Selection|null}=$props();
  const telegram=untrack(()=>s.expansion?.telegram);
  const selectionPath=untrack(()=>s.expansion?.selection);
  const desktop=untrack(()=>s.expansion?.replay);
  const monthly=untrack(()=>s.expansion?.monthly);
  let year=$state<number|undefined>(new Date().getFullYear());
  const draft=untrack(()=>s.draft!);
  const f=draft.flow,version=draft.version!;
  const opening=untrack(()=>s.opening);
  const rule=$derived(starts.active.find(row=>sameVersion(version,row.version)));
  const enabled=untrack(()=>s.expansion?.local);
  const initial=()=>Object.fromEntries(f.params.map(p=>[p.id,p.preset??'']));
  let values=$state<Record<string,string>>({...initial(),...draft.once});
  let jobs=$state.raw<Job[]>([]);
  let result=$state.raw<Report|null>(null);
  let error=$state(''),active=$state(false),token=0,alive=true;
  const ready=$derived(f.params.every(p=>p.kind==='build'?jobs.some(j=>j.mark?.run===values[p.id]&&!!j.mark?.run):values[p.id]?.trim()));
  const runningJob=$derived(f.params.filter(p=>p.kind==='build'&&jobs.some(j=>!!j.mark?.run&&j.mark.run===values[p.id]&&['running','queued'].includes(j.state))).length===1);
  let waiting=$state(false);
  function amount(value:string){
    const [whole,part]=value.split('.');
    if(!/^-?\d+$/.test(whole))return value;
    const format=new Intl.NumberFormat(dateLocale());
    const point=format.formatToParts(1.1).find(p=>p.type==='decimal')?.value??'.';
    return (whole==='-0'?'-0':format.format(BigInt(whole)))+(part?point+part:'');
  }
  const month=(i:number)=>new Date(2026,i,1).toLocaleString(dateLocale(),{month:'long'});
  async function load(){
    if(!enabled||!f.params.some(p=>p.kind==='build'))return;
    try{
      const snapshot=await invoke<{quiet:boolean;jobs:Job[]}>('bg_jobs_snapshot');
      if(alive&&!snapshot.quiet)jobs=snapshot.jobs.filter(j=>!j.remote&&j.mark?.run);
    }catch{if(alive)error='source'}
  }
  onMount(()=>{
    s.opening=null;
    void load();
    if(!desktop&&!telegram&&!selectionPath&&opening?.ticket&&sameVersion(version,opening.rule.version)&&enabled&&ready&&!monthly&&!Object.keys(draft.once).length){
      void run(undefined,opening.ticket);
    }
  });
  onDestroy(()=>{alive=false;if(active)cancel()});
  function cancel(){
    if(picking){void papers.end();return}
    if(active)void invoke('flow_cancel',{token}).catch(()=>{});
    token++;active=false;error='stopped';values=initial();result=null;
  }
  let picking=false;
  onDestroy(()=>{if(picking)void papers.end()});
  async function startReport(){
    if(!monthly||!year||active||picking||!values[monthly.month])return;
    picking=active=true;
    try{
      const chosen=year+'-'+values[monthly.month].padStart(2,'0');
      if(await papers.launch(version,chosen)&&alive){
        picking=false;
        s.consume();values=initial();s.pane='edit';
        report();
      }
    }finally{picking=active=false}
  }
  async function run(origin?:'clock'|'job',activation?:number){
    if(active||!enabled||!ready)return;
    if(origin&&(!rule||origin==='job'&&!runningJob))return;
    const wait=origin&&rule?{origin,rule:rule.id}:null;
    waiting=!!wait;
    token=Math.max(Date.now(),token+1);
    const key=token;
    const answers:Record<string,string|{id:number;run:string}>={};
    if(!activation)for(const p of f.params){
      const v=values[p.id];
      if(p.kind==='build'){
        const job=jobs.find(j=>j.mark?.run===v&&!!j.mark?.run);
        if(!job){error='source';return;}
        answers[p.id]={id:job.id,run:v};
      }else answers[p.id]=v;
    }
    error='';active=true;s.consume();
    try{
      const data=await invoke<Report>('flow_execute',{token,version,answers,activation:activation??null,wait});
      if(alive&&key===token)result=data;
    }catch(e){
      if(alive&&key===token)error=['stopped','source','input','unsupported','conflict','stale','timeout'].includes(String(e))?String(e):'storage';
    }finally{if(alive&&key===token)active=false;}
  }
</script>
{#if desktop}
  <RunDesk/>
{:else}
<section class="card stack trace" data-scheme-session>
  <div class="bar">
    <span class="symbol"><Icon name="zap" size={20}/></span>
    <span class="flex1 title"><small>{w('run')} · v{version.revision}</small><b>{f.name}</b></span>
    {#if opening}<span class="tag" data-start-origin={opening.origin}>{w('start.origin.'+opening.origin)}</span>{/if}
    {#if active}
      <button data-run-stop class="danger" onclick={cancel}><Icon name="square"/>{w('stopRun')}</button>
    {:else}
      <button data-run-close onclick={()=>s.pane='edit'}><Icon name="x"/>{w('done')}</button>
    {/if}
  </div>
  {#if telegram}
    <RunTelegram {version} path={telegram}/>
  {:else if selectionPath}
    {#key selection?.id}
      <RunSelection {version} path={selectionPath} {selection}/>
    {/key}
  {:else if monthly}
    {#if papers.view}
      <div class="bar warn"><span class="flex1">{doc('flowActive')}</span><button onclick={report}>{doc('goReport')}</button></div>
    {:else}
      <span class="hint">{doc('flowIntro')}</span>
      <details data-run-report-recipe>
        <summary>{doc('repeat.recipe')}</summary>
        <p>{doc('repeat.roles',{files:f.params.find(p=>p.id===monthly.documents.files)?.name??w('kind.files'),folder:f.params.find(p=>p.id===monthly.documents.folder)?.name??w('kind.folder')})}</p>
        <p>{doc('repeat.cells',monthly.documents.columns)}</p>
        <p>{doc('repeat.checks')} · {monthly.documents.outputs.join(' · ').toUpperCase()}</p>
      </details>
      <div class="inputs">
        <label class="entry"><b>{doc('monthName')}</b>
          <select data-run-report-period disabled={active} bind:value={values[monthly.month]}><option value="">{w('select')}</option>
            {#each Array(12) as _,i}<option value={String(i+1)}>{month(i)}</option>{/each}
          </select>
        </label>
        <label class="entry"><b>{doc('year')}</b><input type="number" min="1900" max="9999" data-run-report-year disabled={active} bind:value={year}/></label>
      </div>
      {#if papers.error}<div class="bar warn" role="alert">{doc('err.'+papers.error)}</div>{/if}
      <div class="bar">
        <button class="primary" data-run-report-start disabled={active||!values[monthly.month]||!year||!Number.isInteger(year)||year<1900||year>9999} onclick={startReport}><Icon name="folder"/>{doc('flowStart')}</button>
      </div>
    {/if}
  {:else if !enabled}
    <div class="bar warn" data-run-unavailable><Icon name="alert"/><span class="flex1">{w('unsupported')}</span>
      <button onclick={()=>s.preview()}>{w('trial')}</button>
    </div>
  {:else if result}
    <div class="bar" data-run-result={result.ok?'ok':'failed'} aria-live="polite">
      <h2 class="flex1" class:good={result.ok}>{w(result.ok?'finish':'failed')}</h2>
      <button onclick={()=>{result=null;values=initial();void load()}}>{w('replay')}</button>
    </div>
    {#each result.steps as item}
      {@const data=item.data}
      <div class="bar entry" class:nested={item.address.includes('/')}>
        <span class="tinyid">{item.address}</span>
        <div class="flex1 title"><small>{item.version?'v'+item.version.revision+' · ':''}{w('result.'+data.kind)}</small>
          <b>{item.address.includes('/')?(s.heads.find(h=>h.version.id===item.version?.id)?.name??w('child')):title(f,item.address)}</b>
        </div>
        <div class="detail" data-run-value={data.kind}>
          {#if data.kind==='sum'}
            <strong>{amount(data.value)}</strong><small>{w('sumCount')} · {data.count}</small>
          {:else if data.kind==='text'}<bdi>{data.value}</bdi>
          {:else if data.kind==='condition'}{w(data.yes?'yes':'no')}
          {:else if data.kind==='joined'}{w('linked')} · {data.count}
          {:else if data.kind==='build'}
            <b>№ {data.id} · {w('state.'+data.state)}</b>
            <small>{w('events')} · {data.events+data.omitted}</small>
            {#if data.passed!==null}<small>{w('counts')} · {data.passed} / {data.failed}</small>{/if}
          {:else}{w('result.'+data.kind)}{/if}
        </div>
        <Icon name={item.success?'circle-check':'chevron-right'}/>
      </div>
    {/each}
  {:else if active}
    <div role="status" class="bar"><Icon name="activity"/>{w(waiting?'start.waiting':'active')} · Esc × 2</div>
  {:else}
    <span class="hint">{w('readonly')}</span>
    <div class="inputs">
      {#each f.params as p (p.id)}
        <label class="entry">
          <b>{p.name} · {w('kind.'+p.kind)}</b>
          {#if p.kind==='month'}
            <select data-run-input={p.id} bind:value={values[p.id]}><option value="">{w('select')}</option>
              {#each Array(12) as _,i}<option value={String(i+1)}>{month(i)}</option>{/each}
            </select>
          {:else if p.kind==='switch'}
            <select data-run-input={p.id} bind:value={values[p.id]}><option value="">{w('select')}</option>
              <option value="true">{w('yes')}</option><option value="false">{w('no')}</option>
            </select>
          {:else if p.kind==='build'}
            <select data-run-input={p.id} bind:value={values[p.id]}>
              <option value="">{w(jobs.length?'select':'noTask')}</option>
              {#each jobs as job}<option value={job.mark?.run}>№ {job.id} · {job.title} · {w('state.'+job.state)}</option>{/each}
            </select>
          {:else}
            <input data-run-input={p.id} bind:value={values[p.id]} maxlength="1000" autocomplete="off"/>
            {#if p.kind==='list'}<small>{w('inputHint')}</small>{/if}
          {/if}
        </label>
      {/each}
    </div>
    {#if error}<div class="bar warn" role="alert">{w('err.'+error)}</div>{/if}
    <div class="bar">
      <button class="primary" data-run-start disabled={!ready} onclick={()=>run()}><Icon name="play"/>{w('execute')}</button>
      {#if rule?.config.schedule}
        <button data-start-wait="clock" disabled={!ready} onclick={()=>run('clock')}>
          <Icon name="clock-3"/>{w('start.once')} · {displayClock(rule.config.schedule.minute)}
        </button>
      {/if}
      {#if rule?.config.job&&f.params.some(p=>p.kind==='build')}
        <button data-start-wait="job" disabled={!ready||!runningJob} onclick={()=>run('job')}>
          <Icon name="activity"/>{w('start.onJob')} · {w('start.'+rule.config.job)}
        </button>
      {/if}
      {#if f.params.some(p=>p.kind==='build')}<button onclick={load}><Icon name="refresh-cw"/>{w('readRun')}</button>{/if}
    </div>
  {/if}
</section>
{/if}
<style>
  .trace{gap:16px}
  .trace .entry{padding:14px}
  .inputs{display:grid;gap:10px;grid-template-columns:repeat(auto-fit,minmax(min(315px,100%),1fr))}
  .detail{display:grid;gap:2px;max-width:100%}
  .detail strong{font-size:26px;font-variant-numeric:tabular-nums;letter-spacing:-.03em;color:var(--ok)}
  .detail bdi{max-width:450px;width:100%}
  .nested{margin-left:20px}
</style>

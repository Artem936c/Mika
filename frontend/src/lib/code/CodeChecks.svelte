<script lang="ts">
  import {onDestroy, onMount} from 'svelte';
  import {invoke} from '@tauri-apps/api/core';
  import {t} from '../i18n';
  import Icon from '../Icon.svelte';
  import {label, type Report} from '../projectView';
  import {canShow, languages, matches, type Language, type Plan, type Profile, type Run} from './evidence';
  import {forgetProjectJob,inspectionProfile,recordProjectJob} from './session';
  import CodeReview from './CodeReview.svelte';
  import ProjectInspection from './ProjectInspection.svelte';
  import {parserAvailable} from './inspection';
  import CodeNotes from './CodeNotes.svelte';
  import {matchesSource, type ReviewSheet} from './contract';

  let {session, report, root, example, lost}: {
    session:number; report:Report; root:number; example:Language|null; lost:(key:number)=>void
  } = $props();
  let profiles = $state.raw<Profile[]>([]);
  let selected = $state(-1);
  let plan = $state.raw<Plan|null>(null);
  let run = $state.raw<Run|null>(null);
  let started = $state.raw<{run:string;job:number}|null>(null);
  let busy = $state(true);
  let accepting = $state(false);
  let notes = $state.raw<ReviewSheet|null|undefined>(undefined);
  let reviewing = $state(false);
  let inspecting = $state(false);
  let stopping = $state(false);
  let issue = $state('');
  let disconnected = $state(false);
  let request = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let panel: HTMLDivElement;
  const options = $derived(profiles.map((profile,i) => ({profile,i})).filter(o => o.profile.root===root));
  const profile = $derived(profiles[selected]);
  const parser = $derived(issue==='untrusted' && profile && parserAvailable(profile.language));
  const live = $derived(started !== null && !run?.verdict);
  const verdict = $derived(run ? canShow(run) : null);
  const capability = $derived(plan || run ? 'available' : issue === 'missing_runtime' ? 'missing' : 'locked');

  function next() {
    clearTimeout(timer);
    return ++request;
  }
  function rejected(error:unknown, id:number) {
    if (id !== request) return;
    if (String(error)==='revoked') {lost(session); return;}
    issue=String(error);
    busy=false;
  }
  async function command<T>(id:number, action:string, more:Record<string,unknown>={}):Promise<T> {
    const value=await invoke<T>('project_checks',{key:session, request:{action,...more}});
    if (action==='begin' && typeof value==='number') recordProjectJob(session,value,root);
    if(id!==request) throw 'stale';
    if(!await invoke<boolean>('project_is_open',{key:session})) throw 'revoked';
    if(id!==request) throw 'stale';
    return value;
  }
  async function inspect() {
    const id=next();
    issue='';
    disconnected=false;
    busy=true;
    accepting=false;
    plan=null;
    run=null;
    started=null;
    try {
      profiles=await command<Profile[]>(id,'profiles');
      const latest=await command<Run|null>(id,'status');
      if(latest && latest.task_id===report.task_id && latest.epoch===report.epoch &&
          profiles[latest.profile]?.root===root && profiles[latest.profile]?.language===latest.language){
        recordProjectJob(session,latest.job,root);
        selected=latest.profile;
        run=latest;
        started={run:latest.run,job:latest.job};
        busy=false;
        if (latest.verdict===null) schedule(id, latest.run, latest.job);
        return;
      }
      const remembered=inspectionProfile(session,root);
      if(!latest && inspectionProfile(session)===null) forgetProjectJob(session);
      const choices=profiles.map((p,i)=>({p,i})).filter(item=>item.p.root===root);
      selected=choices.find(item=>item.i===remembered)?.i ??
        choices.find(item=>item.p.language===example)?.i ??
        choices.find(item=>item.p.language==='typescript' && item.p.entry && choices[0]?.p.language==='javascript' &&
          item.p.directory===choices[0]?.p.directory)?.i ?? choices[0]?.i ?? -1;
      if(selected>=0) await prepare(selected);
      else busy=false;
    } catch(error){rejected(error,id);}
  }
  async function prepare(index:number){
    const id=next();
    selected=index;
    notes=undefined;
    reviewing=false;
    plan=null;
    run=null;
    started=null;
    busy=true;
    accepting=false;
    stopping=false;
    disconnected=false;
    issue='';
    try {
      const nextPlan=await command<Plan>(id,'prepare',{profile:index});
      if(nextPlan.task_id!==report.task_id || nextPlan.epoch!==report.epoch || nextPlan.profile!==index ||
         nextPlan.root!==root || nextPlan.language!==profiles[index]?.language) throw 'unapproved';
      if(nextPlan.contract && !matchesSource(nextPlan.contract.review,report,root)) throw 'changed';
      plan=nextPlan;
      notes=plan.contract?.review;
      busy=false;
    } catch(error){rejected(error,id);}
  }
  async function review() {
    if(reviewing || busy || started) return;
    const id=request;
    reviewing=true;
    try {
      const data=await command<ReviewSheet|null>(id,'review',{profile:selected});
      if(data && !matchesSource(data,report,root)) throw 'changed';
      notes=data;
    } catch(error) {rejected(error,id);}
    finally {if(id===request) reviewing=false;}
  }
  function schedule(id:number, runId:string, job:number) {
    if(id===request) timer=setTimeout(()=>void poll(id,runId,job),400);
  }
  async function poll(id:number, runId:string, job:number){
    try {
      const data=await command<Run|null>(id,'status');
      if(!data || !matches(data,report.task_id,report.epoch,runId,job) ||
          data.profile!==selected || data.language!==profiles[selected]?.language){
        throw 'unconfirmed';
      }
      disconnected=false;
      busy=false;
      run=data;
      if(data.verdict===null) schedule(id,runId,job);
      else stopping=false;
    } catch(error) {
      if (id!==request) return;
      if (String(error)==='revoked') {lost(session); return;}
      // Never borrow the previous job's success after a lost or delayed reply.
      disconnected=true;
      busy=false;
      schedule(id,runId,job);
    }
  }
  async function begin(){
    const approval=plan;
    if(!approval || busy || !accepting) return;
    const id=next();
    busy=true;
    issue='';
    accepting=false;
    plan=null;
    panel.scrollTop=0;
    try {
      const job=await command<number>(id,'begin',{ticket:approval.ticket,approved:true});
      started={run:approval.ticket,job};
      await poll(id,approval.ticket,job);
    } catch(error){rejected(error,id);}
  }
  async function stop(){
    const current=started;
    if(!current || !live || stopping) return;
    const id=next();
    stopping=true;
    try {
      const stopped=await command<boolean>(id,'stop',{run:current.run});
      if(!stopped) throw 'unconfirmed';
      await poll(id,current.run,current.job);
    } catch(error) {
      if (id===request) {
        stopping=false;
        if(String(error)==='revoked') lost(session);
        else {disconnected=true; schedule(id,current.run,current.job);}
      }
    }
  }
  function refresh() {
    if (!started || busy || live || disconnected) return;
    if (run?.verdict==='verified' || run?.verdict==='already_passing') {
      busy=true;
      void poll(next(),started.run,started.job);
    }
  }
  onMount(()=>{void inspect();});
  onDestroy(()=>{next();});
</script>

<svelte:window onfocus={refresh}/>

<div class="checks" class:planned={!!plan && !parser && !run && !disconnected} bind:this={panel} data-code-checks>
  {#if profile}
    <div class="package" class:short={!!plan && options.length===1}>
      <span class="mark"><Icon name="term" size={19} /></span>
      <div class="identity">
        {#if options.length>1}
          <select aria-label={t('code.profile')} disabled={busy || live || disconnected || inspecting} value={selected}
            onchange={(e)=>void prepare(Number(e.currentTarget.value))}>
            {#each options as o}
              <option value={o.i}>{languages[o.profile.language]} · {o.profile.directory || o.profile.name || '/'}</option>
            {/each}
          </select>
        {:else}
          <strong>{languages[profile.language]}{profile.name ? ' · '+profile.name : ''}</strong>
        {/if}
        <small>{[profile.manifest,profile.lock,profile.sdk].filter(Boolean).join(' · ') || profile.entry || '/'}</small>
      </div>
      {#if live}
        <button class="bt" onclick={stop} disabled={stopping}><Icon name="stop" size={14}/>{t(stopping ? 'code.stopping' : 'code.stop')}</button>
      {:else if run}
        <button class="bt" disabled={busy} onclick={()=>void prepare(selected)}>{t('code.repeat')}</button>
      {/if}
    </div>
    {#if disconnected}
      <div role="alert" class="problem">{t('code.disconnected')}</div>
    {:else if run}
      {#if live}
        <div class="active" role="status">
          <span class="pulse"></span>{run.phase ? t(`code.phase.${run.phase}`) : t('code.queued')}
        </div>
      {:else if verdict && !busy}
        <div class="outcome" class:good={verdict==='verified' || verdict==='already_passing'} role="status">
          <Icon name={verdict==='verified' || verdict==='already_passing'?'check':'alert'} size={17} />
          <b>{t(`code.verdict.${verdict}`)}</b>
        </div>
      {/if}
      <CodeReview {run} {session} {root} {lost} {refresh}/>
    {:else if parser}
      <p class="inspection-scope">{t('project.untrusted')}</p>
      {#key selected}
        <ProjectInspection {session} {root} {lost} {profile} {report} index={selected} activity={value=>inspecting=value}/>
      {/key}
    {:else}
      <div class="plan-body">
      <details open={!plan && !busy}>
        <summary>{t('code.inspection')}</summary>
        <dl>
          {#each [[t('code.entry'),profile.entry],[t('code.workspace'),profile.workspace],[t('code.manifest'),profile.manifest],[t('code.lock'),profile.lock],[t('code.sdk'),profile.sdk]] as [name,value]}
            {#if value}<dt>{name}</dt><dd><bdi>{value}</bdi></dd>{/if}
          {/each}
        </dl>
        <div class="capabilities">
          <span>{t('code.read')} · {t('code.ready')}</span>
          {#each ['build','execute','test'] as cap}
            <span>{cap==='build'?t('code.build'):cap==='test'?t('code.test'):t('code.execute')} · {cap==='build' && ['python','javascript','web','php','sql','powershell'].includes(profile.language) ? t('code.no_build') : t(`code.${capability}`)}</span>
          {/each}
          <span>{t('code.debug')} · {t('code.unverified')}</span>
          <span>{t('code.release')} · {t('code.unverified')}</span>
        </div>
        {#if profile.hints.length}
          <p>{t('code.hints')}</p>
          {#each profile.hints as hint}
            <small>{hint.source}</small><pre>{hint.command}</pre>
          {/each}
        {/if}
      </details>
      {#if notes}
        <details data-contract-findings>
          <summary>{t('contract.review')} · {notes.notes.length}</summary>
          <CodeNotes {notes} plan={plan?.contract}/>
        </details>
      {:else if notes===null}
        <p>{t('contract.unknown')}</p>
      {:else if !busy && profile.language==='rust' && report.files.some(f=>f.root===root && f.path.endsWith('src/escape.rs'))}
        <button class="bt review-only" disabled={reviewing} onclick={review}>{t('contract.review')}</button>
      {/if}
      {#if plan}
        <section>
          <b>{t(plan.contract?'contract.heading':plan.diff?'code.patch_title':'code.audit_title')}</b>
          <p>{t(plan.contract?'contract.explain':plan.diff?'code.patch_hint':'code.audit_hint')}</p>
          <div class="tags">
            <span>{t('code.recordings')}</span><span>{t('code.audit_count')}</span><span>{t('code.time',{n:plan.timeout})}</span>
          </div>
        </section>
        <details>
          <summary>{t('code.commands',{n:plan.files.length})}</summary>
          <p>{t('code.boundaries')}</p>
          <small>{t('project.version')} · {plan.version}</small>
          {#each plan.files as f}<code><bdi>{f}</bdi></code>{/each}
          {#each plan.tools as tool}
            <code><bdi>{tool.path}</bdi></code>
            <small>SHA-256 · {tool.sha256}</small>
          {/each}
          {#if plan.language==='sql'}<code>SQLite · :memory:</code>{/if}
          {#each plan.probes as probe}
            <pre>{probe.executable} {JSON.stringify(probe.args)}</pre>
          {/each}
          {#each plan.batches as step}
            <small>{t(`code.phase.${step.phase}`)}</small>
            {#each step.commands as cmd}
              <pre>{cmd.executable} {JSON.stringify(cmd.args)}</pre>
            {/each}
          {/each}
          {#each plan.contract?.steps ?? [] as trial}
            <small>{t(`contract.${trial.kind}`)} · {trial.version.slice(0,9)}</small>
            <pre>{trial.command.executable} {JSON.stringify(trial.command.args)}</pre>
          {/each}
        </details>
      {/if}
      </div>
      {#if plan}
        <div class="approval">
          <label class="permit">
            <input type="checkbox" bind:checked={accepting} disabled={busy}/>
            {t(plan.language==='sql'?'code.consent_sql':'code.consent')}
          </label>
          <button class="bt pri start" disabled={busy || !accepting || reviewing} onclick={begin}>
            <Icon name="check" size={16}/>{t(plan.diff?'code.begin':'code.verify')}
          </button>
        </div>
      {/if}
    {/if}
  {:else if !busy && !issue}
    <div class="problem">{t('code.none')}</div>
  {/if}
  {#if busy}<p role="status">{t('code.preparing')}</p>{/if}
  {#if issue && !parser}
    <div class="problem" role="status">{label(issue)}</div>
    {#if issue!=='untrusted' && issue!=='missing_runtime'}
      <button class="bt" onclick={inspect}>{t('code.refresh')}</button>
    {/if}
  {/if}
</div>

<style>
  .review-only {font-size:12px; padding:6px 10px; margin-top:5px}
  .inspection-scope { font-size:12px; margin:0 0 8px; }
  .checks {
    height: clamp(245px, calc(100cqh - 196px), 650px); overflow-y: auto; scrollbar-width: thin;
    border: 1px solid var(--line2); border-radius: 15px; padding: 10px 13px;
    background: rgba(0,0,0,.10); font-size: 13px; line-height: 1.45; overflow-wrap: anywhere;
  }
  .package, .active, .outcome, .tags, .capabilities, .permit { display:flex; align-items:center; gap:9px; }
  .planned { display:flex; flex-direction:column; }
  .planned .plan-body { min-height:80px; overflow-y:auto; scrollbar-width:thin; padding-right:4px; }
  .planned .approval { flex:none; border-top:1px solid var(--line); padding-top:8px; }
  .package { margin-bottom:7px; }
  .short .identity { display:flex; flex-wrap:wrap; gap:1px 12px; align-items:baseline; }
  .short .mark { display:none; }
  .short small { margin:0; }
  .approval { display:flex; align-items:center; gap:12px; margin-top:7px; }
  .approval button { flex:none; }
  @container (width < 450px) { .approval { flex-wrap:wrap; gap:8px; } }
  .identity { flex:1; min-width:0; }
  strong, b { font-weight:650; }
  strong { font-size:14px; }
  .mark { display:grid; place-items:center; width:35px; height:35px; color:var(--ink-v); background:rgba(var(--v-rgb),.13); border-radius:10px; }
  select { max-width:100%; color:var(--ink); background:var(--island); border:1px solid var(--line2); border-radius:7px; font:inherit; padding:4px 7px; }
  small { display:block; color:var(--mute); margin-top:3px; font-size:11.5px; }
  .bt { font-size:12px; padding:7px 10px; gap:6px; }
  .start { padding:8px 11px; font-size:13px; }
  .active, .outcome, .problem { margin:10px 0; padding:11px; background:rgba(255,255,255,.04); border-radius:10px; }
  .active { color:var(--ink-v); }
  .pulse { width:7px; height:7px; flex:none; border-radius:100%; background:var(--ink-v); box-shadow:0 0 0 4px rgba(var(--v-rgb),.16); }
  .problem, .outcome { color:var(--warn); }
  .good { color:var(--ok); }
  section { margin:6px 0; padding:7px 11px; border:1px solid rgba(var(--v-rgb),.25); border-radius:12px; background:rgba(var(--v-rgb),.075); }
  section b { font-size:14px; }
  p { margin:3px 0; color:var(--ink2); }
  .tags, .capabilities { flex-wrap:wrap; gap:5px; margin-top:6px; }
  .tags span, .capabilities span { background:rgba(var(--v-rgb),.12); color:var(--ink-v); border-radius:7px; padding:3px 7px; font-size:11.5px; }
  details { border-top:1px solid var(--line); padding:5px 0 0; margin:5px 0; }
  summary { cursor:pointer; color:var(--ink-v); font-size:12px; }
  dl { display:grid; grid-template-columns:auto minmax(0,1fr); gap:5px 12px; font-size:12px; }
  dt { color:var(--mute); }
  dd { margin:0; user-select:text; }
  pre, code { font:12px/1.55 Consolas,monospace; user-select:text; }
  code { display:block; margin-top:4px; }
  pre { white-space:pre-wrap; overflow-wrap:anywhere; color:var(--ink2); border-radius:7px; background:rgba(0,0,0,.16); padding:8px; max-height:120px; overflow:auto; }
  .permit { cursor:pointer; align-items:flex-start; font-size:12px; margin:0; }
  input[type=checkbox] { appearance:auto; accent-color:var(--v); width:15px; height:15px; margin:1px 0; flex:none; }
  @container (width < 485px) { .checks { padding:10px; } .mark { display:none; } .package { gap:6px; } }
</style>

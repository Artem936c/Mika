<script lang="ts">
  import Icon from '../Icon.svelte';
  import {dateLocale, t} from '../i18n';
  import {desk,type Page,type Tab} from './board.svelte';
  import {definition} from './catalog';
  import {clockAt,countdown,dateAt,sections,type Adjustment,type TaskEntry,type NoteEntry,type Signal,type SignalEntry,type Sound} from './day';
  import {planner as p} from './planner.svelte';
  let {settings,go,prompt}:{settings:(page:Tab)=>void;go:(page:Page)=>void;prompt:(text:string)=>void}=$props();

  const sounds=['voice','bell','quiet'] as const;
  let v=$derived(p.view);
  let tab=$derived(p.section);
  let today=$derived(new Date(p.now*1000).toLocaleDateString(dateLocale(),{day:'numeric',month:'long',weekday:'long'}));
  let locked=$derived(desk.masked||!p.visible);
  let focus=$derived(v?.meetings.find(m=>m.key===v?.until));
  let choices=$derived(v?.meetings.filter(m=>m.linkable&&m.start>p.now&&!m.all_day)??[]);
  let longest=$derived(Math.max(0,...(v?.gaps.map(g=>Math.floor((g.to-g.from)/60))??[])));
  let own=$state(false);
  let todo=$state<TaskEntry>(emptyTask());
  let note=$state<NoteEntry>(emptyNote());
  let saved=$derived(v?.notes.find(n=>n.id===note.id));
  let term=$state('');
  let filter=$derived(term.trim().toLocaleLowerCase());
  let filtered=$derived(v?.notes.filter(n=>[n.title,n.body,n.source,n.quote].some(s=>s?.toLocaleLowerCase().includes(filter)))??[]);
  let sound=$state<Sound>('bell');
  let kind=$state<'timer'|'alarm'>('timer');
  let minutes=$state(25);
  let repeat=$state('none');
  let name=$state('');
  let instant=$state(inTenMinutes());
  let editTask=$state<HTMLInputElement>();
  let flash=$state('');
  const defaultNote=()=>v?.notes[0];
  let selectedOnce=false;
  $effect(()=>{
    if(locked){
      note=emptyNote();todo=emptyTask();term='';name='';selectedOnce=false;flash='';
    }else if(!selectedOnce&&defaultNote()){
      selectedOnce=true;
      if(!note.id&&!note.title&&!note.body)chooseNote(defaultNote()!.id);
    }
  });

  function emptyTask():TaskEntry{return {id:null,text:'',due:null,owner:'me',minutes:null,after:null,run:null};}
  function emptyNote():NoteEntry{return {id:null,title:'',body:'',event:null};}
  function inTenMinutes(){
    const next=new Date(Date.now()+600000);
    return new Date(next.getTime()-next.getTimezoneOffset()*60000).toISOString().slice(0,16);
  }
  function showTask(q:TaskEntry){
    const {id,text,due,owner,minutes,after,run}=q;
    todo={id,text,due,owner,minutes,after,run};
    editTask?.focus();
  }
  async function saveTask(){
    const entry:TaskEntry={...todo,text:todo.text.trim(),due:todo.due||null,minutes:todo.minutes??null};
    if(await p.change({type:'task',entry})){todo=emptyTask();flash=t('plan.todoSaved');}
  }
  async function saveSignal(){
    const entry:SignalEntry=kind==='timer'?{type:kind,title:name.trim(),seconds:Math.round(minutes*60),sound}:
      {type:kind,title:name.trim(),when:instant,repeat,sound};
    if(await p.change({type:'signal',entry})){name='';instant=inTenMinutes();}
  }
  function adjust(r:Signal,edit:Adjustment){
    void p.change({type:'adjust',id:r.id,seen:{due:r.due,paused:r.paused,sound:r.sound},edit});
  }
  function chooseNote(id:number){
    const n=v?.notes.find(row=>row.id===id);
    note=n?{id:n.id,title:n.title,body:n.body,event:n.event}:emptyNote();
    flash='';
  }
  async function saveNote(){
    const entry={...note,title:note.title.trim()};
    if(await p.change({type:'note',entry,selection:null})){
      chooseNote(entry.id??v?.notes[0]?.id??0);
      flash=t('plan.noteSaved');
    }
  }
  function changeTab(s:typeof tab){
    p.section=s;flash='';p.error=null;
  }
</script>

{#snippet soundOptions()}
  {#each sounds as s}<option value={s}>{t('plan.'+s as 'plan.voice'|'plan.quiet'|'plan.bell')}</option>{/each}
{/snippet}

<section class="planner" style:--tone={definition(tab).tone} data-day={tab}>
  <div class="intro">
    <h1>{t('plan.planner')}</h1><span>{today}</span>
  </div>
  <nav aria-label={t('plan.planner')}>
    {#each sections as s}
      <button data-section={s} aria-pressed={tab===s} onclick={()=>changeTab(s)}>
        <Icon name={definition(s).icon} size={17}/>{t(definition(s).name)}
      </button>
    {/each}
  </nav>
  {#if locked}
    <aside data-day-locked><Icon name="lock-keyhole"/>{t('board.masked')}</aside>
  {:else if !v}
    <aside><button class="flat" onclick={()=>p.refresh()}><Icon name="refresh-cw"/>{t('plan.failed')}</button></aside>
  {:else if !(tab==='notes'?v.writing:v.daily)}
    <aside><button class="flat" onclick={()=>settings('tools')}><Icon name="set"/>{t('plan.disabled')}</button></aside>
  {:else}
    {#if p.error}
      <aside role="alert" class="warn">{t(p.error)}
        <button class="plain" aria-label={t('board.close')} onclick={()=>p.error=null}><Icon name="x"/></button>
      </aside>
    {:else if flash}<span class="feedback" role="status">{flash}</span>{/if}

    {#if tab==='today'}
      {#if v.calendar!=='fresh'}
        <aside class:warn={v.calendar==='stale'}>
          <Icon name="calendar-days"/>{t(v.calendar==='stale'?'plan.stale':'plan.missing')}
          <button class="flat" onclick={()=>settings('tools')}>{t('plan.connect')}<Icon name="arrow-right" size={15}/></button>
        </aside>
      {/if}
      <div class="cols">
        <div class="stack">
          <article class="lead">
            <h2>{t('plan.available')}</h2>
            <div class="figure"><b>{v.calendar==='fresh'?longest:'—'}</b><span>{t('plan.min')}</span></div>
            {#if v.calendar==='fresh'}
              <div class="times">
                {#each v.gaps as gap}
                  <span data-gap>{clockAt(gap.from)} – {clockAt(gap.to)} <small>{t('plan.span',{n:Math.floor((gap.to-gap.from)/60)})}</small></span>
                {:else}<p>{t('plan.noTime')}</p>{/each}
              </div>
              <div class="duo big">
                <label>{t('plan.beforeWho')}
                  <select data-until value={focus?.key??''} onchange={e=>p.target(e.currentTarget.value||null)}>
                    {#if !focus}<option value="">{t('plan.noUpcoming')}</option>{/if}
                    {#each choices as m}
                      <option value={m.key}>{dateAt(m.start)} · {clockAt(m.start)} · {m.title}</option>
                    {/each}
                  </select>
                </label>
                <label>{t('plan.reserve')}
                  <input type="number" min="0" max="120" data-reserve value={p.buffer}
                    onchange={e=>p.setBuffer(e.currentTarget.valueAsNumber)}/>
                </label>
              </div>
            {/if}
          </article>
          <article>
            <h2>{t('plan.fits')}</h2>
            {#each v.tasks.filter(e=>v?.fit.includes(e.id)) as q (q.id)}
              <button data-fit={q.id} class="fit" onclick={()=>{changeTab('todos');showTask(q)}}>
                <i></i><strong>{q.text}</strong><span>{t('plan.span',{n:q.minutes??0})}</span><Icon name="chevron-right" size={14}/>
              </button>
            {:else}
              <p>{t(v.tasks.some(e=>e.minutes)?'plan.noneFit':'plan.fitNone')}</p>
              <button class="flat" onclick={()=>changeTab('todos')}><Icon name="plus" size={15}/>{t('plan.addTask')}</button>
            {/each}
          </article>
        </div>
        <article>
          <h2>{t('plan.schedule')}</h2>
          {#each v.meetings as m}
            {@const signal=v.signals.find(s=>s.event===m.key)}
            <div class="entry meeting" class:chosen={focus?.key===m.key}>
              <div class="when"><b>{m.all_day?t('plan.full'):clockAt(m.start)}</b><small>{dateAt(m.start)}</small></div>
              <div class="fill">
                <strong>{m.title}</strong>
                {#if m.location}<p>{m.location}</p>{/if}
                {#if m.conflict}<small class="warn">{t('plan.collision')}</small>{/if}
                <div class="actions">
                  {#if signal}<button class="flat" data-before onclick={()=>changeTab('time')}><Icon name="bell" size={14}/>{t('plan.armed',{time:clockAt(signal.due)})}</button>
                  {:else if m.linkable&&!m.all_day&&m.start-p.buffer*60>p.now&&v.calendar==='fresh'}
                    <button class="flat" data-arm disabled={p.saving} onclick={()=>p.change({type:'signal',entry:{type:'before',event:m.key,lead:p.buffer,sound:'bell'}})}><Icon name="bell" size={14}/>{t('plan.beforeClick',{n:p.buffer})}</button>
                  {/if}
                </div>
              </div>
            </div>
          {:else}<p>{t('plan.noUpcoming')}</p>{/each}
        </article>
      </div>

    {:else if tab==='todos'}
      <div class="cols">
        <article>
          <div class="pair"><h2>{t('board.todos')}</h2>
            <button class="chip" aria-pressed={own} onclick={()=>own=!own}>{t(own?'plan.all':'plan.own')}</button>
          </div>
          {#each v.tasks.filter(q=>!own||(q.available&&q.owner==='me')) as q (q.id)}
            <div class="entry row" data-todo={q.id} class:done={q.done}>
              <button class="box" data-check aria-label={q.text} aria-pressed={q.done}
                disabled={p.saving||(!q.done&&!q.available)} onclick={()=>p.change({type:'toggle',id:q.id,done:!q.done})}>
                {#if q.done}<Icon name="check" size={13}/>{:else if !q.available}<Icon name="lock-keyhole" size={12}/>{/if}
              </button>
              <div class="fill">
                <strong>{q.text}</strong>
                <div class="meta">
                  <span class:ok={q.available}>{t(q.done?'plan.done':q.available?'plan.ready':'plan.blocked')}</span>
                  <span>{t(q.owner==='me'?'plan.me':q.owner==='mika'?'plan.mika':'plan.other')}</span>
                  {#if q.minutes}<span>{t('plan.span',{n:q.minutes})}</span>{/if}
                  {#if q.due}<span>{new Date(q.due+'T12:00').toLocaleDateString(dateLocale(),{day:'numeric',month:'short'})}</span>{/if}
                </div>
                {#if q.after&&!q.done}
                  <p class="dep"><Icon name="workflow" size={13}/>{v.tasks.find(item=>item.id===q.after)?.text??t('plan.missingTask')}</p>
                {/if}
                {#if q.run}
                  <button class="flat" onclick={()=>go('orders')}><Icon name="activity" size={14}/>{q.verified?t('plan.verified'):v.checks.find(item=>item.run===q.run)?.title??t('plan.oldRun')} · {t('plan.viewCheck')}</button>
                {/if}
              </div>
              {#if !q.done}<button class="plain" aria-label={t('plan.edit')} onclick={()=>showTask(q)}><Icon name="pencil" size={15}/></button>{/if}
            </div>
          {:else}
            <p>{t('plan.blank')}</p>
          {/each}
        </article>
        <article>
          <h2>{t(todo.id?'plan.edit':'plan.addTask')}</h2>
          <form onsubmit={e=>{e.preventDefault();void saveTask();}}>
            <label>{t('plan.taskName')}<input data-task-text type="text" required maxlength="500" bind:this={editTask} bind:value={todo.text} placeholder={t('plan.example')}/></label>
            <div class="duo">
              <label>{t('plan.when')}<input type="date" value={todo.due??''} oninput={e=>todo.due=e.currentTarget.value||null}/></label>
              <label>{t('plan.estimate')}<input data-minutes type="number" min="1" max="1440" placeholder="15"
                value={todo.minutes??''} oninput={e=>todo.minutes=e.currentTarget.value?e.currentTarget.valueAsNumber:null}/></label>
            </div>
            <label>{t('plan.owner')}<select bind:value={todo.owner}>
              <option value="me">{t('plan.me')}</option><option value="mika">{t('plan.mika')}</option><option value="other">{t('plan.other')}</option>
            </select></label>
            <label>{t('plan.after')}<select bind:value={todo.after} data-after>
              <option value={null}>{t('plan.none')}</option>
              {#if todo.after&&!v.tasks.some(q=>q.id===todo.after)}<option value={todo.after}>{t('plan.missingTask')}</option>{/if}
              {#each v.tasks.filter(q=>q.id!==todo.id) as q}<option value={q.id}>{q.text}</option>{/each}
            </select></label>
            {#if v.checks.length||todo.run}
              <label>{t('plan.check')}<select bind:value={todo.run}>
                <option value={null}>{t('plan.none')}</option>
                {#if todo.run&&!v.checks.some(q=>q.run===todo.run)}
                  <option value={todo.run}>{t('plan.oldRun')}</option>
                {/if}
                {#each v.checks as c}<option value={c.run}>#{c.job} · {c.title}</option>{/each}
              </select></label>
            {/if}
            <div class="actions">
              <button data-save-task type="submit" class="primary" disabled={p.saving||!todo.text.trim()}><Icon name={todo.id?'check':'plus'} size={16}/>{t(todo.id?'plan.save':'plan.add')}</button>
              {#if todo.id}<button type="button" class="flat" onclick={()=>todo=emptyTask()}>{t('plan.close')}</button>{/if}
            </div>
          </form>
          <p class="help">{t('plan.taskHelp')}</p>
        </article>
      </div>
    {:else if tab==='time'}
      <div class="cols">
        <div class="stack">
          {#if v.notices.length}
            <article>
              <h2>{t('plan.recent')}</h2>
              {#each v.notices as item (item.id)}
                <div class="entry">
                  <div class="fill">
                    <small>{dateAt(item.at)} · {clockAt(item.at)}</small>
                    {#if item.kind==='missed'}<strong>{t('plan.missed',{n:item.lines.length})}</strong>{/if}
                    {#each item.lines as line}<p>{line}</p>{/each}
                    {#if item.kind==='offer'}<button class="flat" onclick={()=>prompt(item.lines[0])}>{t('plan.prepare')}<Icon name="arrow-right" size={14}/></button>{/if}
                  </div>
                  <button class="plain" disabled={p.saving} onclick={()=>p.change({type:'dismiss',id:item.id})} aria-label={t('plan.remove')}><Icon name="x" size={15}/></button>
                </div>
              {/each}
            </article>
          {/if}
          <article>
            <h2>{t('plan.upcoming')}</h2>
            {#each v.signals as sig (sig.id)}
              <div class="entry" data-signal={sig.mode}>
                <div class="symbol"><Icon name={sig.mode==='timer'?'timer':sig.mode==='before'?'calendar-days':'bell'} size={19}/></div>
                <div class="fill">
                  <div class="pair">
                    <strong>{sig.title}</strong>
                    <time>{sig.mode==='timer'?countdown(sig,p.now):clockAt(sig.due)}</time>
                  </div>
                  <div class="meta">
                    {#if sig.paused!==null}<span class="ok">{t('plan.paused')}</span>{/if}
                    {#if sig.mode!=='timer'}<span>{dateAt(sig.due)}</span>{/if}
                    {#if sig.mode==='before'}<span>{t('plan.beforeClick',{n:sig.lead??0})}</span>{/if}
                    {#if sig.repeat!=='none'}<span>{sig.repeat==='daily'?t('plan.daily'):sig.repeat==='weekly'?t('plan.weekly'):t('plan.every',{n:sig.repeat.split(':')[1]})}</span>{/if}
                  </div>
                  <div class="actions small">
                    {#if sig.mode==='timer'}
                      {#if sig.paused!==null}
                        <button class="chip" data-resume disabled={p.saving} onclick={()=>adjust(sig,{type:'resume'})}><Icon name="play" size={12}/>{t('plan.resume')}</button>
                      {:else}
                        <button class="chip" data-pause disabled={p.saving} onclick={()=>adjust(sig,{type:'pause'})}><Icon name="pause" size={12}/>{t('plan.pause')}</button>
                      {/if}
                      <button class="chip" data-extend disabled={p.saving} onclick={()=>adjust(sig,{type:'extend',seconds:300})}>{t('plan.extend')}</button>
                    {/if}
                    {#if sig.repeat!=='none'}<button class="chip" disabled={p.saving} onclick={()=>adjust(sig,{type:'skip'})}>{t('plan.skip')}</button>{/if}
                    {#if sig.mode!=='offer'}
                      <select class="sound" disabled={p.saving} aria-label={t('plan.sound')} value={sig.sound}
                        onchange={e=>adjust(sig,{type:'sound',value:e.currentTarget.value as Sound})}>{@render soundOptions()}</select>
                    {/if}
                    <button class="plain" disabled={p.saving} onclick={()=>adjust(sig,{type:'cancel'})} title={t('plan.stop')} aria-label={t('plan.stop')}><Icon name="x" size={15}/></button>
                  </div>
                </div>
              </div>
            {:else}<p>{t('plan.blank')}</p>{/each}
          </article>
        </div>
        <article>
          <h2>{t('plan.addSignal')}</h2>
          <div class="switch">
            <button aria-pressed={kind==='timer'} onclick={()=>kind='timer'}>{t('plan.timer')}</button>
            <button aria-pressed={kind==='alarm'} onclick={()=>kind='alarm'}>{t('plan.alarm')}</button>
            <button onclick={()=>changeTab('today')}>{t('plan.linked')}<Icon name="arrow-right" size={13}/></button>
          </div>
          <form onsubmit={e=>{e.preventDefault();void saveSignal()}}>
            <label>{t('plan.title')}<input data-signal-name bind:value={name} placeholder={t('plan.signalExample')} maxlength="200" required/></label>
            {#if kind==='timer'}
              <label>{t('plan.estimate')}<input type="number" data-duration min="1" max="527040" bind:value={minutes} required/></label>
              <div class="switch quick">
                {#each [5,10,15,25,45] as n}
                  <button class="chip" type="button" aria-pressed={minutes===n} onclick={()=>minutes=n}>{n}</button>
                {/each}
              </div>
            {:else}
              <label>{t('plan.ringAt')}<input type="datetime-local" bind:value={instant} required/></label>
              <label>{t('plan.repeat')}<select bind:value={repeat}>
                <option value="none">{t('plan.once')}</option><option value="daily">{t('plan.daily')}</option>
                <option value="weekly">{t('plan.weekly')}</option><option value="every:30">{t('plan.every',{n:30})}</option>
              </select></label>
            {/if}
            <label>{t('plan.sound')}<select bind:value={sound}>{@render soundOptions()}</select></label>
            <button data-save-signal type="submit" class="primary" disabled={p.saving||!name.trim()}><Icon name={kind==='timer'?'play':'bell'} size={15}/>{t('plan.start')}</button>
          </form>
          <p class="help">{t('plan.snoozeHelp')}</p>
        </article>
      </div>

    {:else}
      <div class="cols notes">
        <article>
          <div class="pair">
            <h2>{t('board.notes')}</h2>
            <button class="plain new" title={t('plan.addNote')} aria-label={t('plan.addNote')} onclick={()=>chooseNote(0)}><Icon name="plus" size={18}/></button>
          </div>
          <input type="search" placeholder={t('home.search')} aria-label={t('home.search')} bind:value={term}/>
          <div class="list">
            {#each filtered as savedNote (savedNote.id)}
              <button data-note={savedNote.id} aria-pressed={savedNote.id===note.id} onclick={()=>chooseNote(savedNote.id)}>
                <Icon name={savedNote.quote?'file-text':'notebook-pen'} size={17}/>
                <span><strong>{savedNote.title}</strong>
                  {#if savedNote.event}<small>{v.meetings.find(m=>m.key===savedNote.event)?.title??t('plan.ended')}</small>{/if}
                </span>
              </button>
            {:else}<p>{t(filter?'home.noMatch':'plan.blank')}</p>{/each}
          </div>
          <p class="help">{t('plan.help')}</p>
        </article>
        <article>
          <div class="pair">
            <h2>{saved?t('plan.edit'):t('plan.addNote')}</h2>
            {#if saved&&v.daily}
              <button class="flat" disabled={p.saving} onclick={async()=>{
                if(saved&&await p.change({type:'note_task',id:saved.id}))changeTab('todos');
              }}><Icon name="circle-check" size={16}/>{t('plan.turn')}</button>
            {/if}
          </div>
          <form onsubmit={e=>{e.preventDefault();void saveNote();}}>
            <label>{t('plan.title')}<input bind:value={note.title} data-note-title maxlength="240" required/></label>
            {#if saved?.quote}
              <section class="quote">
                <div class="pair"><h3>{t('plan.quote')}</h3><small>{saved.source}</small></div>
                <div class="versions">
                  <div><small>{t('plan.original')} · {saved.version?.slice(0,8)}</small><blockquote>{saved.quote}</blockquote></div>
                  {#if saved.latest}
                    <div data-latest><small>{t('plan.revision')} · {saved.revision?.slice(0,8)}</small><blockquote>{saved.latest}</blockquote></div>
                  {/if}
                </div>
                <p>{t('plan.sourceHelp')}</p>
              </section>
            {/if}
            <label>{t(saved?.quote?'plan.editNote':'plan.body')}
              <textarea rows={saved?.quote?3:6} data-body maxlength="16000" bind:value={note.body} required={!saved?.quote}></textarea>
            </label>
            {#if v.daily}
              <label>{t('plan.pin')}<select bind:value={note.event}>
                <option value={null}>{t('plan.noPin')}</option>
                {#if note.event&&!v.meetings.some(m=>m.key===note.event)}<option value={note.event}>{t('plan.ended')}</option>{/if}
                {#each v.meetings.filter(m=>m.linkable) as m}
                  <option value={m.key}>{dateAt(m.start)} · {m.title}</option>
                {/each}
              </select></label>
            {/if}
            <button type="submit" class="primary" data-save-note disabled={p.saving||!note.title.trim()||(!saved?.quote&&!note.body.trim())}><Icon name="check" size={16}/>{t('plan.save')}</button>
          </form>
        </article>
      </div>
    {/if}
  {/if}
</section>

<style>
  .planner{display:flex;flex-direction:column;gap:18px;padding-bottom:20px;min-width:0;color:var(--ink);max-width:1360px;
    margin:0 auto;width:100%;container-type:inline-size;--wash:color-mix(in srgb,var(--tone) 10%,transparent);
    --edge:color-mix(in srgb,var(--tone) 23%,transparent)}
  .intro,.pair,nav,.entry,.meta,.actions,.fit,.switch,.times,aside,button,.dep{display:flex;align-items:center;gap:10px}
  .intro,.pair,aside{justify-content:space-between;flex-wrap:wrap}
  h1,h2,h3,strong,p,blockquote{margin:0;overflow-wrap:anywhere}
  .intro span,p,small{color:var(--sub)}
  .intro span{font-size:14px}.intro span::first-letter{text-transform:uppercase}
  h1{font-size:clamp(23px,3vw,32px);letter-spacing:-.04em;font-weight:680}
  h2{font-size:17px;font-weight:650;letter-spacing:-.02em}
  h3,strong{font-size:14px;line-height:1.5;font-weight:620}
  p{font-size:13px;line-height:1.55}
  small{font-size:12px;font-weight:500;overflow-wrap:anywhere}
  button,input,select,textarea{font:inherit;border:1px solid transparent;color:inherit;min-width:0;max-width:100%;box-sizing:border-box}
  button{font-size:13px;cursor:pointer;color:var(--sub);background:transparent;gap:7px;
     font-weight:580;padding:8px 10px;border-radius:10px;line-height:1.35;justify-content:center;transition:background .15s,color .15s}
  button:hover:enabled{background:var(--line);color:var(--ink)}
  button:disabled{opacity:.55;cursor:default}
  input:focus,textarea:focus,select:focus,button:focus-visible{outline:none;border-color:var(--tone);box-shadow:0 0 0 2px var(--wash)}
  nav{padding:4px;border-radius:15px;background:var(--surface);border:1px solid var(--line);gap:3px;align-self:flex-start;max-width:100%}
  nav button{padding:10px clamp(12px,2vw,28px)}
  nav button[aria-pressed=true],.switch [aria-pressed=true],.list button[aria-pressed=true],.chip[aria-pressed=true],.new{color:var(--tone);background:var(--wash)}
  .cols{display:grid;grid-template-columns:minmax(0,1.2fr) minmax(330px,.94fr);gap:18px;align-items:start}
  .cols.notes{grid-template-columns:minmax(245px,.65fr) minmax(0,1.4fr)}
  .stack,article,form,label,.fill{min-width:0;display:flex;flex-direction:column;gap:15px}
  article,aside{background:var(--surface);border:1px solid var(--line);border-radius:20px;padding:clamp(16px,2.1vw,28px)}
  .lead{background:radial-gradient(ellipse at 110% -10%,var(--edge),transparent 68%),var(--surface)}
  .pair{gap:8px;align-items:center}
  .pair strong{flex:1;min-width:88px}
  .figure{display:flex;align-items:baseline;gap:8px;color:var(--tone)}
  .figure b{font-size:50px;line-height:1;letter-spacing:-.05em;font-weight:610}
  .figure span{font-weight:570;font-size:19px}
  .times{flex-wrap:wrap}
  .times span{font-size:14px;font-weight:570;display:inline-flex;align-items:center;gap:10px;padding:8px 10px;
    background:var(--wash);border:1px solid var(--edge);border-radius:10px}
  .times small{color:var(--tone)}
  .entry{align-items:flex-start}
  .entry+.entry{border-top:1px solid var(--line);padding-top:17px}
  .when{display:flex;flex-direction:column;gap:5px;min-width:65px}
  .when b{font-size:17px;font-variant-numeric:tabular-nums}
  .chosen b,.feedback,.flat{color:var(--tone)}
  .fit{justify-content:flex-start;background:var(--line);text-align:left;color:var(--ink)}
  .fit i{flex:none;width:7px;height:7px;background:var(--tone);border-radius:50%}
  .fit strong{flex:1}.fit span{color:var(--tone);white-space:nowrap}
  .fill{flex:1;gap:6px}
  .done strong{color:var(--sub);text-decoration:line-through}
  .meta{font-size:12px;flex-wrap:wrap;gap:5px 12px;color:var(--sub)}
  .box,.plain{padding:6px;min-height:30px;flex:none}
  .box{width:21px;height:21px;min-height:0;padding:0;margin-top:2px;border-color:var(--line2);border-radius:7px}
  .box[aria-pressed=true]{color:var(--tone);background:var(--wash);border-color:var(--edge)}
  .flat{padding:4px;align-self:flex-start;text-align:left}
  .chip,.switch button,.sound{background:var(--line);font-size:12px;border:1px solid var(--line);padding:6px 10px;border-radius:9px}
  .chip{color:var(--ink2)}
  .sound{width:auto;min-height:30px;max-width:148px}
  .ok{color:var(--ok)}
  .warn{color:var(--warn,#edbb79)}
  .intro+nav+aside{margin:0}
  .actions,.switch{flex-wrap:wrap;gap:6px}
  .switch button{flex:1;white-space:nowrap}
  .small{padding-top:4px}
  .small .plain{margin-left:auto}
  .quick{margin-top:-6px}
  .dep{font-size:12px;overflow-wrap:anywhere}
  time{font-size:21px;letter-spacing:-.025em;font-weight:620;color:var(--tone);font-variant-numeric:tabular-nums}
  .symbol{flex:none;display:grid;place-items:center;width:35px;height:35px;border-radius:12px;color:var(--tone);background:var(--wash)}
  label{font-size:12px;color:var(--ink2);font-weight:570;gap:8px}
  input,textarea,select{background:color-mix(in srgb,var(--panel) 69%,transparent);color:var(--ink);border:1px solid var(--line2);
    border-radius:10px;width:100%;min-height:39px;padding:9px 11px;font-size:13px;font-weight:460;color-scheme:dark}
  option{background:var(--panel);color:var(--ink)}
  textarea{resize:vertical;line-height:1.55}
  .primary{align-self:flex-start;background:var(--v,#8063eb);color:#fff;padding:10px 16px;min-height:38px;border:1px solid #ffffff14}
  .primary:hover:enabled{background:color-mix(in srgb,var(--v,#8063eb) 88%,white);color:#fff}
  .duo,.versions{display:grid;gap:12px;grid-template-columns:repeat(2,minmax(0,1fr));align-items:end}
  .big{grid-template-columns:minmax(0,1fr) minmax(112px,.47fr)}
  .help,.quote p{font-size:12px}
  .list{display:flex;flex-direction:column;gap:4px;max-height:55dvh;overflow:auto}
  .list button{justify-content:flex-start;text-align:left;align-items:flex-start;gap:10px;padding:12px}
  .list span{display:grid;gap:5px;min-width:0}
  .list strong{font-size:13px}
  .quote{background:var(--wash);border:1px solid var(--edge);border-radius:13px;padding:15px;display:grid;gap:11px}
  .versions{align-items:stretch;grid-template-columns:repeat(auto-fit,minmax(min(100%,180px),1fr))}
  .versions>div{min-width:0}
  blockquote{color:var(--ink2);font-size:14px;line-height:1.55;padding-left:13px;border-left:2px solid var(--tone);margin-top:8px;
    white-space:pre-wrap;max-height:22dvh;overflow:auto}
  .feedback,aside{font-size:13px}
  @container (width<770px){
    nav{position:sticky;top:0;z-index:3;box-shadow:0 0 0 5px var(--panel)}
    .cols,.cols.notes{grid-template-columns:minmax(0,1fr)}
    nav{align-self:stretch}nav button{flex:1;padding:8px}
    .list{max-height:170px}
  }
  @container (width<540px){
    nav{display:grid;grid-template-columns:1fr 1fr}
    .symbol{display:none}
    .duo,.big{grid-template-columns:1fr}
    .intro span{font-size:12px}
    .list{max-height:124px}
  }
</style>

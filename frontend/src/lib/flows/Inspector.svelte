<script lang="ts">
  import Icon from '../Icon.svelte';
  import {dateLocale} from '../i18n';
  import {studio as s,title,opTitle,call} from './studio.svelte';
  import {word as w} from './create';
  import {label} from './demo';
  import {kinds,jobs,checks,signals,signalKind,canSet,type Kind,type Job,type Op,type Param,type Link,type Flow,type Signal,type Head} from './model';
  const d=$derived(s.draft!);
  const f=$derived(d.flow);
  const n=$derived(f.nodes.find(n=>n.id===s.active));
  let adding=$state<Kind>('text');
  let key=$state('');
  let versions=$state.raw<Head[]>([]);
  let child=$state.raw<Flow|null>(null);
  let branch=$state(0);
  let source=$state(0);
  const current=$derived(n?.op.kind==='call'?n.op.link:n?.op.kind==='parallel'?n.op.lanes[branch]:undefined);
  const others=$derived(s.heads.filter(h=>h.version.id!==d.version?.id));
  function patch(op:Op){if(n)s.edit({edit:'op',op,id:n.id});}
  const first=(k:Kind)=>f.params.find(p=>p.kind===k)?.id??'';
  function action(job:Job):Op{return {kind:'do',job,args:jobs[job].map(first)}}
  const empty=():Link=>({version:{id:0,revision:0},bindings:{}});
  function type(k:string){
    const id=f.params[0]?.id??'';
    if(k==='check')patch({kind:k,input:id,test:'available'});
    else if(k==='ask')patch({kind:k,input:id});
    else if(k==='wait')patch({kind:k,signal:'build',input:first('build'),seconds:60});
    else if(k==='repeat')patch({kind:k,job:'scroll',input:first('window'),seconds:30,limit:8,until:'found'});
    else if(k==='call')patch({kind:k,link:empty()});
    else if(k==='parallel')patch({kind:k,lanes:[empty(),empty()]});
    else if(k==='do')patch(action('present'));
    branch=0;
  }
  function amend(next:Link){
    if(n?.op.kind==='call')patch({...n.op,link:next});
    if(n?.op.kind==='parallel')patch({...n.op,lanes:n.op.lanes.map((x,i)=>i===branch?next:x)});
  }
  function chooseVersion(revision:number){
    const head=versions.find(h=>h.version.revision===revision);
    if(head)amend({version:head.version,bindings:{}});
  }
  $effect(()=>{
    const id=current?.version.id??0,revision=current?.version.revision??0;
    let alive=true;
    child=null;versions=[];source=id;
    if(id){
      void Promise.all([call<Flow>('read',{version:{id,revision}}),call<Head[]>('history',{id})]).then(([flow,list])=>{
        if(alive){child=flow;versions=list;}
      }).catch(()=>{if(alive)s.error='version'});
    }
    return ()=>{alive=false};
  });
  function add(){
    const id=d.nextParam;
    s.edit({edit:'new',param:{kind:adding,preset:null,name:key.trim()||w('kind.'+adding)+' '+id}});
    key='';
  }
  const month=(n:number)=>new Date(2026,n,1).toLocaleString(dateLocale(),{month:'long'});
</script>

{#snippet routes(value:string,change:(id:string)=>void,port:string,terminal=true)}
  <label>{w('port.'+port)}
    <select data-scheme-fallback={port==='fallback'?true:undefined} data-scheme-port={port} {value} onchange={e=>change(e.currentTarget.value)}>
      <option value="">{w('select')}</option>
      {#if terminal}<option value="end">{w('end')}</option><option value="stop">{w('stop')}</option>{/if}
      {#each f.nodes as node}<option value={node.id}>{node.id.toUpperCase()} · {title(f,node.id)}</option>{/each}
    </select>
  </label>
{/snippet}
{#snippet bindParam(value:string,change:(id:string)=>void,kind?:Kind,name?:string)}
  <label>{name||w(kind?'kind.'+kind:'input')}
    <select {value} onchange={e=>change(e.currentTarget.value)}>
      <option value="">{w('select')}</option>
      {#each f.params.filter(p=>!kind||p.kind===kind) as p}
        <option value={p.id}>{p.name}</option>
      {/each}
    </select>
  </label>
{/snippet}
{#snippet field(p:Param,temporary:boolean)}
  {@const v=temporary?(d.once[p.id]??''):(p.preset??'')}
  {@const change=(value:string)=>s.edit({edit:temporary?'once':'preset',id:p.id,value:value||null})}
  <label>{w(temporary?'once':'preset')}
    {#if p.kind==='month'||p.kind==='switch'}
      <select data-scheme-input={p.id} value={v} onchange={e=>change(e.currentTarget.value)}>
        <option value="">—</option>
        {#if p.kind==='month'}
          {#each Array(12) as _,i}<option value={String(i+1)}>{month(i)}</option>{/each}
        {:else}<option value="true">{w('yes')}</option><option value="false">{w('no')}</option>{/if}
      </select>
    {:else}
      <input data-scheme-input={p.id} maxlength="1000" value={v} onchange={e=>change(e.currentTarget.value)}/>
    {/if}
  </label>
{/snippet}
<div class="inspector stack">
  <div class="switch tabs">
    <button aria-pressed={s.tab==='step'} onclick={()=>s.tab='step'}>{w('step')}</button>
    <button data-scheme-params aria-pressed={s.tab==='params'} onclick={()=>s.tab='params'}>{w('params')} · {f.params.length}</button>
    <button title={w('setup')} aria-label={w('setup')} data-scheme-settings aria-pressed={s.tab==='setup'} onclick={()=>s.tab='setup'}><Icon name="settings-2"/></button>
  </div>
  {#if s.tab==='params'}
    {#each f.params as p (p.id)}
      <div class="card stack">
        <div class="bar">
          <input class="flex1" maxlength="30" value={p.name} aria-label={w('field')} onchange={e=>s.edit({edit:'param',param:{...p,name:e.currentTarget.value}})}/>
          <button title={w('delete')} aria-label={w('delete')} onclick={()=>s.edit({edit:'forget',id:p.id})}><Icon name="trash" size={14}/></button>
        </div>
        <label>{w('type')}
          <select value={p.kind} onchange={e=>s.edit({edit:'param',param:{...p,kind:e.currentTarget.value as Kind,preset:null}})}>
            {#each kinds as k}<option value={k}>{w('kind.'+k)}</option>{/each}
          </select>
        </label>
        {#if canSet(p.kind)}
          <div class="pair">{@render field(p,false)}{@render field(p,true)}</div>
          {#if p.kind==='list'}<small>{w('inputHint')}</small>{/if}
          {#if d.once[p.id]!==undefined}<small class="good" data-scheme-once={p.id}>{w('once')} · {p.kind==='month'?month(+d.once[p.id]-1):d.once[p.id]}</small>{/if}
        {:else}<small>{w('given')}</small>{/if}
      </div>
    {/each}
    {#if f.params.length<8}
      <div class="card stack">
        <b>{w('plus')}</b>
        <div class="pair">
          <input bind:value={key} aria-label={w('field')} placeholder={w('field')} maxlength="30"/>
          <select bind:value={adding} aria-label={w('type')}>{#each kinds as k}<option value={k}>{w('kind.'+k)}</option>{/each}</select>
        </div>
        <button data-scheme-param-new onclick={add}><Icon name="plus"/>{w('plus')}</button>
      </div>
    {/if}
  {:else if s.tab==='setup'}
    <label>{w('activation')}<input data-scheme-activation maxlength="160" value={f.phrase} onchange={e=>s.edit({edit:'phrase',phrase:e.currentTarget.value})}/></label>
    {@render routes(f.first,to=>s.edit({edit:'first',to}),'first',false)}
    <label class="bar"><input type="checkbox" checked={f.no_search} onchange={e=>s.edit({edit:'no_search',value:e.currentTarget.checked})}/>{w('limit')}</label>
    <small>{w('count')} · {f.nodes.length} / 20</small>
    <small>{w('params')} · {f.params.length} / 8</small>
    {#if d.version}<button onclick={()=>s.save(true)}><Icon name="copy"/>{w('saveCopy')}</button>{/if}
  {:else if n}
    {@const o=n.op}
    <div class="bar"><span class="tinyid">{n.id.toUpperCase()}</span><b class="flex1">{opTitle(o)}</b>
      <button aria-label={w('remove')} title={w('remove')} data-scheme-remove onclick={()=>s.edit({edit:'remove',id:n.id})}><Icon name="trash" size={15}/></button></div>
    <label>{w('label')}<input maxlength="80" value={n.label} placeholder={opTitle(o)} onchange={e=>s.edit({edit:'label',id:n.id,label:e.currentTarget.value})}/></label>
    <label>{w('type')}
      <select data-scheme-op value={o.kind} onchange={e=>type(e.currentTarget.value)}>
        {#if o.kind==='legacy'||o.kind==='element'}<option value={o.kind}>{w('op.'+o.kind)}</option>{/if}
        {#each ['do','check','ask','repeat','wait','call','parallel'] as k}
          <option value={k}>{w('op.'+k)}</option>
        {/each}
      </select>
    </label>
    {#if o.kind==='do'}
      <label>{w('op.do')}<select data-scheme-job value={o.job} onchange={e=>patch(action(e.currentTarget.value as Job))}>
        {#each Object.keys(jobs) as job}<option value={job}>{w('job.'+job)}</option>{/each}
      </select></label>
      {#each jobs[o.job] as k,i}
        {@render bindParam(o.args[i],id=>patch({...o,args:o.args.map((a,j)=>i===j?id:a)}),k)}
      {/each}
    {:else if o.kind==='check'||o.kind==='ask'}
      {@render bindParam(o.input,input=>patch({...o,input}))}
      {#if o.kind==='check'}
        <label>{w('op.check')}<select value={o.test} onchange={e=>patch({...o,test:e.currentTarget.value as typeof o.test})}>
          {#each checks as test}<option value={test}>{w('test.'+test)}</option>{/each}
        </select></label>
      {/if}
    {:else if o.kind==='repeat'||o.kind==='wait'}
      {#if o.kind==='repeat'}
        <label>{w('op.do')}<select value={o.job} onchange={e=>patch(e.currentTarget.value==='scroll'?{...o,job:'scroll',input:first('window'),until:'found'}:{...o,job:'inspect',input:first('files'),until:'complete'})}>
          <option value="scroll">{w('job.scroll')}</option><option value="inspect">{w('job.inspect')}</option>
        </select></label>
        {@render bindParam(o.input,input=>patch({...o,input}),o.job==='scroll'?'window':'files')}
        <label>{w('attempts')}<input type="number" min="1" max="50" value={o.limit} onchange={e=>patch({...o,limit:Number(e.currentTarget.value)})}/></label>
        <small>{w('until')} · {w('test.'+o.until)}</small>
      {:else}
        <label>{w('op.wait')}<select value={o.signal} onchange={e=>{const signal=e.currentTarget.value as Signal;patch({...o,signal,input:first(signalKind(signal))})}}>
          {#each signals as sig}<option value={sig}>{w('signal.'+sig)}</option>{/each}
        </select></label>
        {@render bindParam(o.input,input=>patch({...o,input}),signalKind(o.signal))}
      {/if}
      <label>{w('timeout')}<input type="number" min="1" max="600" value={o.seconds} onchange={e=>patch({...o,seconds:Number(e.currentTarget.value)})}/></label>
    {:else if o.kind==='element'}
      <span class="hint">{label('do.'+o.step.action)} · {label('role.'+o.step.role)} · {label('effect.'+o.step.effect)}</span>
      {@render bindParam(o.window,window=>patch({...o,window}),'window')}
      {#if o.value!==null}{@render bindParam(o.value,value=>patch({...o,value}),o.step.target==='month'?'month':'text')}{/if}
    {:else if o.kind==='legacy'}
      <span class="hint">{w('data')} · {o.index} · {opTitle(o)}</span>
    {:else}
      {#if o.kind==='parallel'}
        <div class="bar">
          {#each o.lanes as lane,i}<button aria-pressed={branch===i} onclick={()=>branch=i}>{i+1}</button>{/each}
          {#if o.lanes.length<4}<button title={w('parallelAdd')} aria-label={w('parallelAdd')} onclick={()=>{patch({...o,lanes:[...o.lanes,empty()]});branch=o.lanes.length}}><Icon name="plus"/></button>{/if}
          {#if o.lanes.length>2}<button title={w('delete')} aria-label={w('delete')} onclick={()=>{patch({...o,lanes:o.lanes.filter((_,i)=>i!==branch)});branch=0}}><Icon name="trash"/></button>{/if}
        </div>
      {/if}
      <label>{w('child')}<select value={source} onchange={e=>{
        const h=others.find(h=>h.version.id===Number(e.currentTarget.value));amend(h?{version:h.version,bindings:{}}:empty());
      }}><option value={0}>{w('select')}</option>{#each others as h}<option value={h.version.id}>{h.name}</option>{/each}</select></label>
      {#if current?.version.id&&child}
        <select aria-label={w('versions')} value={current.version.revision} onchange={e=>chooseVersion(Number(e.currentTarget.value))}>
          {#each versions as h}<option value={h.version.revision}>v{h.version.revision} · {h.name}</option>{/each}
        </select>
        {#each child.params as p}
          {@render bindParam(current.bindings[p.id]??'',id=>{
            if(!current)return;
            const bindings={...current.bindings};
            if(id)bindings[p.id]=id;else delete bindings[p.id];amend({...current,bindings});
          },p.kind,p.name)}
        {/each}
      {/if}
    {/if}
    {#each ['next','fallback'] as port}
      {@render routes(port==='next'?n.next:n.fallback,to=>s.edit({edit:'link',id:n.id,port:port==='next'?'next':'fallback',to}),port)}
    {/each}
  {/if}
</div>

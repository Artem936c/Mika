<script lang="ts">
  import {studio as s,title} from './studio.svelte';
  import {word as w} from './create';
  import {compare} from './draft';
  import {dateLocale} from '../i18n';
  import type {Flow} from './model';
  import Icon from '../Icon.svelte';
  const d=$derived(s.draft!),p=$derived(s.previous);
  const param=(f:Flow,id:string)=>{
    const v=f.params.find(item=>item.id===id);
    if(!v)return '—';
    const val=v.kind==='month'&&v.preset?new Date(2026,+v.preset-1,1).toLocaleString(dateLocale(),{month:'long'}):v.preset;
    return [v.name,w('kind.'+v.kind),val].filter(Boolean).join(' · ');
  };
  function details(f:Flow,id:string){
    const op=f.nodes.find(n=>n.id===id)?.op;
    const input=(pid:string)=>f.params.find(p=>p.id===pid)?.name??pid;
    if(!op)return '';
    switch(op.kind){
      case 'do':return [w('job.'+op.job),...op.args.map(input)].join(' · ');
      case 'legacy':return [w('data'),op.index,...op.args.map(input)].join(' · ');
      case 'check':return w('test.'+op.test)+' · '+input(op.input);
      case 'ask':return w('op.ask')+' · '+input(op.input);
      case 'wait':return [w('signal.'+op.signal),input(op.input),w('timeout')+' '+op.seconds].join(' · ');
      case 'repeat':return [w('job.'+op.job)+' × '+op.limit,input(op.input),w('timeout')+' '+op.seconds].join(' · ');
      case 'element':return [input(op.window),op.value?input(op.value):''].filter(Boolean).join(' · ');
      default:return (op.kind==='call'?[op.link]:op.lanes).map(l=>
        [(s.heads.find(h=>h.version.id===l.version.id)?.name??w('unknown'))+' v'+l.version.revision,
          ...Object.values(l.bindings).map(input)].join(' · ')).join(' / ');
    }
  }
  const line=(f:Flow,id:string)=>{
    const n=f.nodes.find(item=>item.id===id);
    return n?title(f,id)+' → '+title(f,n.next)+' / '+title(f,n.fallback):'—';
  };
</script>
<section class="stack card" data-scheme-history>
  <div class="bar">
    <h2 class="flex1">{w('versions')}</h2>
    <button onclick={()=>s.pane='edit'}><Icon name="x"/>{w('done')}</button>
  </div>
  <div class="bar">
    {#each s.revision as r}
      <button data-scheme-compare={r.version.revision} aria-pressed={p?.version.revision===r.version.revision} onclick={()=>s.compare(r.version)}>
        v{r.version.revision} · {new Date(r.changed).toLocaleString(dateLocale())}
      </button>
    {/each}
  </div>
  {#if p}
    {@const diff=compare(p.flow,d.flow)}
    <h3>{w('diff')} · v{p.version.revision} → {w('current')}</h3>
    {#if !diff.setup&&!diff.params.length&&!diff.steps.length}<span class="hint">{w('same')}</span>{/if}
    {#if diff.setup}
      <div class="pair entry">
        {#each [p.flow,d.flow] as f}
          <div class="stack"><b>{f.name}</b><small>{f.phrase} · {w('start')} {f.first} · {w('limit')} {w(f.no_search?'yes':'no')}</small></div>
        {/each}
      </div>
    {/if}
    {#each [...diff.params,...diff.steps] as id}
      <div class="stack entry" data-scheme-diff={id}>
        <b>{id.toUpperCase()}</b>
        <div class="pair">
          {#each [p.flow,d.flow] as f,i}
            <div class="stack"><small>{w(i?'current':'before')}</small>
              {id.startsWith('p')?param(f,id):line(f,id)}
              {#if id.startsWith('s')&&f.nodes.some(n=>n.id===id)}
                <small>{details(f,id)}</small>
              {/if}
            </div>
          {/each}
        </div>
      </div>
    {/each}
    <div class="bar"><button class="primary" data-scheme-restore disabled={s.busy||s.dirty||p.version.revision>=d.version!.revision} onclick={()=>s.restore()}><Icon name="rotate-ccw"/>{w('restore')}</button></div>
  {/if}
</section>

<script lang="ts">
  import {studio as s,title} from './studio.svelte';
  import {word as w} from './create';
  import Simulation from './Simulation.svelte';
  import Icon from '../Icon.svelte';
  const plan=$derived(s.plan!),f=$derived(s.draft!.flow);
  let simulate=$state(false);
  let route=$state(0),at=$state(0);
  const current=$derived(plan.paths[route]??[]);
  const step=$derived(current[at]);
  const effect=(id:string)=>s.expansion?.steps?.find(x=>x.address===id)?.effects??plan.effects.find(e=>e.step===id)?.effects??[];
</script>
<section class="stack card preview" data-scheme-preview>
  <div class="bar">
    <h2 class="flex1">{w('preview')}</h2>
    <button data-scheme-close-trial onclick={()=>s.pane='edit'}><Icon name="x"/>{w('done')}</button>
  </div>
  <span class="hint">{w('noSide')}</span>
  <div class="bar">
    <div class="switch">
      <button data-trial-overview aria-pressed={!simulate} onclick={()=>simulate=false}><Icon name="workflow"/>{w('simulate.route')}</button>
      <button data-trial-simulate aria-pressed={simulate} onclick={()=>simulate=true}><Icon name="play"/>{w('simulate.title')}</button>
    </div>
  </div>
  {#if simulate}
    <Simulation/>
  {:else}
  <div class="bar">
    <label class="flex1">{w('path')}
      <select value={route} onchange={e=>{route=Number(e.currentTarget.value);at=0;}}>
        {#each plan.paths as path,i}
          <option value={i}>{i+1} · {path.slice(0,-1).join(' → ')} · {w(path.at(-1)!)}</option>
        {/each}
      </select>
    </label>
    <small>{w('cost')} · {s.expansion?.cost??plan.cost}</small>
    <button data-scheme-preview-next class="primary" onclick={()=>at=(at+1)%current.length}>{w(at===current.length-1?'restart':'next')}<Icon name="arrow-right"/></button>
  </div>
  {#if plan.paths.length===64}<small>{w('morePaths')}</small>{/if}
  <div class="bar stages">
    {#each current as id,i}
      {#if i>0}<Icon name="chevron-right" size={13}/>{/if}
      <button class:done={i<at} aria-pressed={at===i} onclick={()=>at=i}>{title(f,id)}</button>
    {/each}
  </div>
  {/if}
  <h3>{w('risk')}</h3>
  {#each f.nodes as node}
    {@const tags=effect(node.id)}
    <div class="bar entry" class:focus={!simulate&&step===node.id}>
      <button class="plain flex1" onclick={()=>{s.pane='edit';s.select(node.id)}}>
        <span class="tinyid">{node.id.toUpperCase()}</span>{title(f,node.id)}
      </button>
      {#each tags.length?tags:node.op.kind==='call'||node.op.kind==='parallel'?[]:['none'] as tag}
        <span class="tag" class:caution={['send','network','input','write','unverified'].includes(tag)}>{w('impact.'+tag)}</span>
      {/each}
    </div>
    {#each s.expansion?.steps?.filter(step=>step.address.startsWith(node.id+'/'))??[] as step}
      <div class="bar sub">
        <span class="tinyid">{step.address}</span><b class="flex1">{s.heads.find(h=>h.version.id===step.version?.id)?.name??w('child')} · v{step.version?.revision}</b>
        {#each step.effects as tag}<span class="tag" class:caution={['input','send','write','network','unverified'].includes(tag)}>{w('impact.'+tag)}</span>{/each}
      </div>
    {/each}
  {/each}
</section>
<style>
  .sub{margin-left:24px;border-left:2px solid var(--line2);padding-left:12px}
  .focus{box-shadow:inset 3px 0 var(--ok)}
  .done{color:var(--ok)}
  .stages{padding:14px 0}
</style>

<script lang="ts">
  import {onMount,onDestroy,untrack} from 'svelte';
  import Icon from '../Icon.svelte';
  import {word as w} from './create';
  import {studio as s,title,call} from './studio.svelte';
  import {Simulation,type Result} from './sim.svelte';
  import type {Flow} from './model';
  const draft=untrack(()=>s.draft!);
  const text=(k:string)=>w('simulate.'+k);
  const sim=new Simulation(fixtures=>call<Result>('trial',{flow:draft.flow,base:draft.version,fixtures}));
  const view=$derived(sim.result);
  function name(address:string){
    const f:Flow=draft.flow;
    if(!address.includes('/'))return title(f,address);
    const version=s.expansion?.steps?.find(x=>x.address===address)?.version;
    const name=s.heads.find(h=>h.version.id===version?.id)?.name||w('child');
    return name+' · '+address.split('/').at(-1)?.toUpperCase();
  }
  const risk=(effect:string)=>['input','write','network','send','unverified'].includes(effect);
  onMount(()=>{void sim.load()});
  onDestroy(()=>sim.close());
</script>
<div class="stack simulation" data-trial aria-busy={sim.busy}>
  <div class="bar">
    <span class="flex1 hint">{text('first')}</span>
    <button data-trial-reset onclick={()=>sim.reset()} disabled={sim.busy}><Icon name="rotate-ccw"/>{w('restart')}</button>
  </div>
  {#if sim.failed}
    <div class="warn" role="alert">{text('stale')}</div>
  {:else if view}
    <div class="summary bar" data-trial-end={view.complete?'end':'stop'} role="status">
      <Icon name={view.complete?'circle-check':'square'}/>
      <b class="flex1">{text(view.complete?'end':'stop')}</b>
      <small>{text('actions')} · {view.actions} / {s.expansion?.cost}</small>
      <span class="count">{text('unseen')} · {view.unseen.length}</span>
    </div>
    {#each view.visits as row,i(row.address)}
      <div class="bar entry" data-trial-step={row.address} class:nested={row.address.includes('/')} class:failed={!row.pass}>
        <span class="tinyid">{i+1}</span>
        <div class="title flex1">
          <b>{name(row.address)}</b>
          <small>{row.address} → {['end','stop'].includes(row.to)?w(row.to):row.to}</small>
        </div>
        <div class="bar">
          {#each row.effects as tag}
            <span class="tag" class:caution={risk(tag)}>{w('impact.'+tag)}</span>
          {/each}
          {#if row.limit>1}
            <select aria-label={text('attempt')} value={row.count} disabled={!row.pass||sim.busy}
              onchange={e=>sim.pick(row,true,Number(e.currentTarget.value))}>
              {#each Array(row.limit) as _,idx}<option value={idx+1}>× {idx+1}</option>{/each}
            </select>
          {/if}
        </div>
        {#if row.group}
          <span class="tag">{text('combined')} · {text(row.pass?'pass':'fail')}</span>
        {:else}
          <div class="switch">
            {#each [true,false] as pass}
              <button class:negative={!pass} data-trial-select={String(pass)} aria-pressed={pass===row.pass}
                disabled={sim.busy} onclick={()=>sim.pick(row,pass,row.pass?row.count:1)}>{text(row.kind+(pass?'.yes':'.no'))}</button>
            {/each}
          </div>
        {/if}
      </div>
    {/each}
    <div class="bar">
      <b>{text('unseen')}</b>
      {#each view.unseen as address}
        <span class="tag" data-trial-skipped={address}>{address} · {name(address)}</span>
      {:else}<span class="hint">{text('all')}</span>{/each}
    </div>
    {#if view.other.length}
      <div class="bar">
        <b>{text('other')}</b>
        {#each view.other as alternative}
          <small class="route">{alternative.address} → {['end','stop'].includes(alternative.to)?w(alternative.to):alternative.to}</small>
        {/each}
      </div>
    {/if}
  {/if}
</div>
<style>
  .summary{border:1px solid var(--line2);border-radius:13px;padding:12px;background:rgba(var(--v-rgb),.08)}
  .simulation .entry{padding:10px 13px;border-radius:14px}
  .simulation .entry.failed{box-shadow:inset 3px 0 #e7a443}
  .simulation .negative[aria-pressed=true]{color:color-mix(in srgb,#e7a443,var(--ink) 30%);background:#bd803428}
  .nested{margin-left:min(24px,3vw)}
  .route{font-variant-numeric:tabular-nums;border-radius:8px;padding:5px 8px;background:var(--line)}
</style>

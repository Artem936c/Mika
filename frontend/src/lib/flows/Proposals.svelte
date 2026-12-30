<script lang="ts">
  import Icon from '../Icon.svelte';
  import {dateLocale} from '../i18n';
  import {word as w} from './create';
  import {starts as r} from './starts.svelte';
  const {library}:{library:boolean}=$props();
  const l=(id:string)=>w('start.'+id);
  const stamp=(at:number)=>new Date(at).toLocaleString(dateLocale(),{month:'short',day:'numeric',hour:'2-digit',minute:'2-digit'});
</script>
{#if r.message||r.choices.length}
  <section class="card stack" data-start-resolve>
    <div class="bar">
      {#if r.message}<span role="alert" class="warn flex1">{l('err.'+r.message)}</span>
      {:else}<h2 class="flex1">{l('choose')}</h2>{/if}
      <button title={w('cancel')} aria-label={w('cancel')} disabled={r.pending} onclick={()=>r.close()}><Icon name="x"/></button>
    </div>
    {#if !r.message}
      {#each r.choices as row(row.id)}
        <button class="plain" data-start-choose={row.id} disabled={r.pending} onclick={()=>r.choose(row.id)}>
          <Icon name="workflow"/><span class="title flex1"><b>{row.name}</b><small>{row.phrase} · v{row.version.revision} · № {row.version.id}</small></span><Icon name="chevron-right"/>
        </button>
      {/each}
    {/if}
  </section>
{/if}
{#if library&&r.offers.length}
  <section class="card stack" data-start-offers>
    <div class="bar"><span class="symbol"><Icon name="bell"/></span><h2>{l('suggested')}</h2><span class="count">{r.offers.length}</span></div>
    {#each r.offers as o(o.id)}
      <div class="bar entry">
        <Icon name={o.origin==='job'?'activity':'clock-3'}/>
        <span class="title flex1">
          <b>{o.rule.name} · v{o.rule.version.revision}</b>
          <small>{l(o.late?'late':o.origin==='job'?o.rule.config.job??'job':'origin.clock')}{o.job?' № '+o.job:''} · {stamp(o.at)}</small>
        </span>
        <button class="primary" data-start-review={o.id} disabled={r.pending} onclick={()=>r.take(o.id)}>{l('review')}<Icon name="arrow-right"/></button>
        <button title={l('dismiss')} aria-label={l('dismiss')} disabled={r.pending} data-start-dismiss={o.id} onclick={()=>r.dismiss(o.id)}><Icon name="x"/></button>
      </div>
    {/each}
  </section>
{/if}

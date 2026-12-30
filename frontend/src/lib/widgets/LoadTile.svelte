<script lang="ts">
  import {t} from '../i18n';
  import Icon from '../Icon.svelte';
  import {graph} from './load.svelte';
  import {fresh,measures,metric,colors,pct,segments} from './load';
  import {planner} from './planner.svelte';
  const list=$derived(graph.view?.history??[]);
  const last=$derived(list.at(-1));
</script>
{#if last&&fresh(last.at,planner.now)}
  <div class="gauges">
    {#each measures as key}
      <div class="meter">
        <span>{metric(key)}</span>
        {#if last.data[key]!==null}
          <svg viewBox="-1 -3 102 106" preserveAspectRatio="none" aria-hidden="true">
            {#each segments(list.slice(-24),key) as d}
              <path {d} stroke={colors[key]} stroke-width="1.7" vector-effect="non-scaling-stroke" fill="none"/>
            {/each}
          </svg>
        {/if}
        <b style:color={colors[key]}>{pct(last.data[key])}</b>
      </div>
    {/each}
  </div>
{:else}<p>{t(graph.error??'load.wait')}</p>{/if}
<button data-open-chart onclick={()=>graph.open=true}>{t('load.open')}<Icon name="arrow-right" size={14}/></button>
<style>
  .gauges{display:flex;flex-direction:column;justify-content:space-evenly;gap:6px;flex:1;font-size:12px}
  .meter{display:grid;grid-template-columns:1fr 30% minmax(48px,auto);align-items:center;gap:7px}
  .meter svg{width:100%;height:18px}
  b{font-weight:600;text-align:right;font-variant-numeric:tabular-nums;grid-column:3}
  button{margin-top:10px;cursor:pointer;display:flex;align-items:center;align-self:flex-start;gap:6px;border:0;background:none;color:var(--accent);font-size:12px;padding:4px 0}
  button:hover{text-decoration:underline}
</style>

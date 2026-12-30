<script lang="ts">
  import Sheet from './Sheet.svelte';
  import Icon from '../Icon.svelte';
  import {dateLocale,t} from '../i18n';
  import {desk} from './board.svelte';
  import {graph} from './load.svelte';
  import {planner} from './planner.svelte';
  import {fresh,colors,comparison,measures,metric,moment,pct,segments,valid} from './load';
  let name=$state('');
  const v=$derived(graph.view);
  const rows=$derived(v?.history??[]),last=$derived(rows.at(-1));
  const diff=$derived(v?comparison(v):null);
  const span=$derived(last?last.at-rows[0].at:0);
  const offset=(time:number)=>Math.max(0,Math.min(100,(time-rows[0].at)*100/Math.max(1,span)));
  const tracking=$derived(!desk.quiet&&v?.target);
</script>
<Sheet title={t('board.load')} onclose={()=>graph.open=false} wide>
  <section class="analysis">
    {#if graph.error}<p class="warn" role="alert">{t(graph.error)}</p>{/if}
    {#if v&&last}
      <div class="caption">
        {#if fresh(last.at,planner.now)}
          <strong>{t('load.current')}</strong>
          {#if span>0}<small>{t('load.since',{n:span})} · {moment(last.at)}</small>{/if}
        {:else}
          <strong class="warn">{t('load.stale')}</strong><small>{moment(last.at)}</small>
        {/if}
      </div>
      <div class="charts">
        {#each measures as m}
          <div class="chart" data-chart={m} style:--metric={colors[m]}>
            <label for={'stat-'+m}><span></span>{metric(m)}</label>
            <output id={'stat-'+m}>{pct(last.data[m])}</output>
            <div class="plot">
              {#if tracking&&v.began&&span}
                <i style:left={offset(v.began)+'%'} style:right={100-offset(v.ended??last.at)+'%'}></i>
              {/if}
              {#if rows.some(s=>valid(s.data[m]))}
                <svg viewBox="0 -4 100 108" preserveAspectRatio="none" aria-label={metric(m)} role="img">
                  {#each segments(rows,m) as d}
                    <path {d} fill="none" stroke="currentColor" stroke-width="2" vector-effect="non-scaling-stroke" stroke-linecap="round"/>
                  {/each}
                  {#if valid(last.data[m])}<circle cx="98" cy={100-last.data[m]!} r="2.5" fill="currentColor"/>{/if}
                </svg>
              {:else}<small>{t('load.none')}</small>{/if}
            </div>
          </div>
        {/each}
      </div>
      {#if tracking}
        <div class="caption info">
          <strong>{v.target}</strong>
          <span>{metric(v.phase)}</span>
          {#if v.began}<small>{t('load.begin',{time:moment(v.began)})}</small>{/if}
          {#if v.ended}<small>{t('load.end',{time:moment(v.ended)})}</small>{/if}
          <button disabled={graph.changing} onclick={()=>graph.watch('')}>{t('load.reset')}</button>
        </div>
        <table>
          <thead><tr><th>{t('load.compare')}</th>
            {#each ['before','during','after'] as x}<th>{metric(x as 'before'|'during'|'after')}</th>{/each}
          </tr></thead>
          <tbody>
            {#each measures as key}
              <tr><th>{metric(key)}</th><td>{pct(v.before[key])}</td>
                <td class:rising={diff?.key===key}>{pct(v.during[key])}</td><td>{pct(v.after[key])}</td></tr>
            {/each}
          </tbody>
        </table>
        {#if diff}
          <p class="insight" data-delta><Icon name="activity" size={18}/>
            {t('load.higher',{key:metric(diff.key),n:diff.delta.toLocaleString(dateLocale())})}</p>
        {:else}<p>{t('load.measured')}</p>{/if}
      {:else if !desk.quiet}
        <form onsubmit={e=>{e.preventDefault();void graph.watch(name)}}>
          <label>{t('load.target')}<input data-watch-exe data-start autocomplete="off" placeholder="ffmpeg.exe" maxlength="124" required bind:value={name}/></label>
          <button data-start-watch type="submit" disabled={!name.trim()||graph.changing}>{t('load.watch')}</button>
        </form>
        <p>{t('load.context')}</p>
      {:else}
        <small data-private-chart>{t('load.privacy')}</small>
      {/if}
      <small>{t('load.note')}</small>
    {:else if !graph.error}<p>{t('load.wait')}</p>{/if}
  </section>
</Sheet>
<style>
  .analysis{display:flex;flex-direction:column;gap:14px;min-width:0;font-size:13px;line-height:1.5;container-type:inline-size}
  .caption,.insight,form,.chart label,form label{display:flex;align-items:center;flex-wrap:wrap;gap:10px;min-width:0}
  strong{font-weight:590;overflow-wrap:anywhere}
  small,p,form label,.chart label,.caption span{color:var(--sub);font-size:12px;margin:0}
  .caption>strong,.info button{margin-right:auto}
  .info button{margin-left:auto;margin-right:0}
  .charts{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:10px}
  .chart{padding:14px 13px 10px;background:linear-gradient(165deg,color-mix(in srgb,var(--metric) 11%,transparent),transparent 74%),var(--panel);
    border-radius:15px;border:1px solid var(--line);min-width:0}
  .chart label{gap:7px}
  .chart label span{width:7px;height:7px;border-radius:50%;background:var(--metric)}
  output{color:var(--metric);font-size:clamp(21px,4cqw,28px);font-weight:615;letter-spacing:-.04em;font-variant-numeric:tabular-nums}
  .plot{position:relative;color:var(--metric);height:61px;display:grid;place-items:center;margin-top:8px;
    background:repeating-linear-gradient(var(--line) 0 1px,transparent 1px 15px);isolation:isolate}
  .plot i{position:absolute;top:0;bottom:0;background:color-mix(in srgb,var(--metric) 13%,transparent);
    border-inline:1px dashed color-mix(in srgb,var(--metric) 43%,transparent);z-index:-1}
  .plot svg{width:100%;height:100%;position:absolute;inset:0}
  button,input{min-width:0;border:1px solid var(--line2);border-radius:10px;color:var(--ink);background:#ffffff07;
    cursor:pointer;font:inherit;line-height:1.45;padding:8px 11px}
  button:hover:not(:disabled){background:var(--line2)}
  button:disabled{cursor:default;opacity:.4}
  form{align-items:end}
  form label{flex:1 1 201px;gap:5px}
  input{cursor:text;width:100%;font-size:13px}
  form button{background:var(--v-deep);color:var(--on-v);font-weight:570}
  form button:hover:not(:disabled){background:var(--v-mid)}
  .info{border-top:1px solid var(--line);padding-top:12px;gap:10px}
  .info small{font-variant-numeric:tabular-nums}
  table{border-collapse:collapse;text-align:right;font-variant-numeric:tabular-nums}
  th,td{padding:6px 9px;font-size:12.5px;border-bottom:1px solid var(--line);font-weight:500}
  th{color:var(--sub);font-size:12px}
  th:first-child{text-align:left}
  .warn,.rising{color:#ffc391}
  .insight{background:rgba(var(--v-rgb),.09);border-radius:11px;color:var(--accent);padding:11px 13px;flex-wrap:nowrap}
  .insight :global(svg){flex:none}
  @container(max-width:590px){.charts{grid-template-columns:repeat(2,minmax(0,1fr))}.plot{height:46px}th,td{padding-inline:3px}}
</style>

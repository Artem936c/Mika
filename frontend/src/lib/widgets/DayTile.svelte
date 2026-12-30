<script lang="ts">
  import { planner } from './planner.svelte';
  import type { Section } from './day';
  import { definition,type Projection } from './catalog';
  import { t, type MessageKey } from '../i18n';
  import Icon from '../Icon.svelte';
  let {section,info,compact,open}:{section:Section;info:Projection;compact:boolean;open:(s:Section)=>void}=$props();
  let tasks=$derived(planner.view?.tasks.filter(q=>q.available&&q.owner==='me'&&!q.done).slice(0,compact?1:3)??[]);
  let first=$derived(planner.view?.signals[0]);
  let hot=$derived(section==='time'&&planner.view?.notices[0]);
  let cta=$derived<MessageKey>(section==='todos'&&!tasks.length?'plan.addTask':
    section==='time'&&!first&&!hot?'plan.addSignal':section==='notes'&&info.status==='empty'?'plan.addNote':'plan.show');
</script>

<div class="tileBody" style:--tone={definition(section).tone}>
  {#if section==='todos'&&tasks.length}
    <div class="shortlist">
      {#each tasks as row (row.id)}
        <button title={row.text} class="todo" disabled={planner.saving}
          onclick={()=>planner.change({type:'toggle',id:row.id,done:true})}>
          <span><Icon name="check" size={12}/></span><b>{row.text}</b>
          {#if row.minutes}<small>{t('plan.span',{n:row.minutes})}</small>{/if}
        </button>
      {/each}
    </div>
  {:else}
    <div class="value">
      <strong class:clock={section==='time'&&info.status==='live'} class:no={info.status!=='live'}>{info.headline}</strong>
      {#if info.lines.length}<span>{info.lines[0]}</span>{/if}
      {#if hot}<span class="new"><i></i>{hot.kind==='offer'?t('plan.offer'):hot.kind==='missed'?t('plan.missed',{n:hot.lines.length}):hot.lines[0]}</span>{/if}
    </div>
  {/if}
  <footer>
    <button class="open" data-day-open={section} onclick={()=>open(section)}>
      {#if cta!=='plan.show'}<Icon name="plus" size={14}/>{/if}
      {t(cta)}
      {#if cta==='plan.show'}<Icon name="arrow-right" size={14}/>{/if}
    </button>
    {#if section==='time'&&first?.mode==='timer'}
      <button class="adjust" aria-label={t(first.paused?'plan.resume':'plan.pause')} disabled={planner.saving}
        onclick={()=>first&&planner.change({type:'adjust',id:first.id,seen:{due:first.due,paused:first.paused,sound:first.sound},edit:{type:first.paused?'resume':'pause'}})}>
        <Icon name={first.paused?'play':'pause'} size={14}/>
      </button>
    {/if}
  </footer>
</div>

<style>
  .tileBody,.value,.shortlist{flex:1;min-width:0;display:flex;flex-direction:column;justify-content:center;gap:6px}
  .value{align-items:flex-start}.value>*{max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
  strong{font-weight:650;letter-spacing:-.025em;color:var(--ink);font-size:17px}
  .value .clock{font-size:clamp(25px,2.4vw,36px);line-height:1.1;font-variant-numeric:tabular-nums}
  .value .no{font-size:13px;font-weight:460;color:var(--sub);white-space:normal;letter-spacing:0}
  footer,button{display:flex;align-items:center;gap:6px}
  footer{justify-content:space-between;margin-top:auto}
  button{cursor:pointer;font-size:12px;font-weight:600;color:var(--tone);background:none;border:0;padding:4px 0;min-width:0}
  button:hover{color:var(--ink)}
  button:disabled{opacity:.55}
  .adjust{border-radius:8px;justify-content:center;width:25px;height:25px;background:var(--line)}
  .todo{width:100%;text-align:left;gap:10px;color:var(--ink2)}
  .todo b{font-weight:540;font-size:13px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
  .todo span{display:grid;place-items:center;width:15px;height:15px;border-radius:5px;border:1px solid var(--line2);flex:none;color:transparent}
  .todo:hover span{color:var(--tone);border-color:var(--tone)}
  .todo small{color:var(--sub);margin-left:auto;white-space:nowrap;font-size:11px}
  .new{color:var(--tone);font-size:12px}
  .new i{display:inline-block;width:6px;height:6px;background:currentColor;margin-right:6px;border-radius:50%}
</style>

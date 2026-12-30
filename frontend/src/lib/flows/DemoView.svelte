<script lang="ts">
  import {onDestroy} from 'svelte';
  import {t} from '../i18n';
  import Icon from '../Icon.svelte';
  import {demonstration as demo} from './demo.svelte';
  import {label,unclear} from './demo';
  const v=$derived(demo.view);
  let deleting=$state(false);
  let search=$state('');
  const available=$derived(demo.choices?.filter(w=>(w.title+' '+w.process).toLowerCase().includes(search.toLowerCase().trim()))??[]);
  const choosing=$derived(!!demo.choices);
  const paused=$derived(v?.status==='paused'||v?.status==='outside');
  function list(){search='';deleting=false;void demo.change({action:'list'});}
  onDestroy(()=>demo.forget());
</script>

<section data-demonstration={v?.status??(choosing?'list':'new')} class="show">
  <header>
    <div class="symbol"><Icon name="mouse-pointer-click" size={22}/></div>
    <div class="fill">
      <h2>{t('demo.title')}</h2>
      {#if v}
        <span class:live={v.status==='watching'} role="status">{label('status.'+v.status)}
          {#if v.active} · {t('demo.slot',{n:v.active})}{/if}
        </span>
      {:else}<p>{t('demo.intro')}</p>{/if}
    </div>
    {#if !v&&!choosing}
      <button data-demo-pick class="primary" disabled={demo.busy} onclick={list}><Icon name="mon" size={16}/>{t('demo.pick')}</button>
    {:else if v&&demo.live}
      <div class="actions">
        {#if v.status!=='full'}
          <button data-demo-pause disabled={demo.busy} onclick={()=>demo.edit({edit:paused?'resume':'pause'})}>
            <Icon name={paused?'play':'pause'} size={14}/>{t(paused?'demo.resume':'demo.pause')}
          </button>
        {/if}
        <button class="primary" data-demo-end disabled={demo.busy} onclick={()=>v&&demo.change({action:'end',task:v.task})}>
          <Icon name="square" size={13}/>{t('demo.end')}
        </button>
      </div>
    {/if}
  </header>
  {#if demo.error}<p class="warning" role="alert">{label('error.'+demo.error)}</p>{/if}
  {#if choosing}
    <input data-demo-search type="search" bind:value={search} placeholder={t('demo.find')} aria-label={t('demo.find')}/>
    <div class="choices">
      {#each available as w (w.token)}
        {@const n=demo.selected.indexOf(w.token)}
        <button data-demo-choice={w.token} aria-pressed={n>=0} disabled={demo.busy||n<0&&demo.selected.length>=8} onclick={()=>demo.pick(w.token)}>
          <span class="num">{#if n>=0}{n+1}{:else}<Icon name="plus" size={15}/>{/if}</span>
          <span class="fill"><bdi>{w.title}</bdi><small><bdi>{w.process}</bdi></small></span>
        </button>
      {:else}<p>{t('demo.noWindows')}</p>{/each}
    </div>
    <p>{t('demo.scope')}</p>
    <div class="actions">
      <button class="primary" data-demo-begin disabled={!demo.selected.length||demo.busy} onclick={()=>demo.change({action:'start',tokens:[...demo.selected]})}>
        <Icon name="play" size={14}/>{t('demo.start',{n:demo.selected.length})}
      </button>
      <button disabled={demo.busy} onclick={()=>demo.forget()}>{t('field.cancel')}</button>
    </div>
  {:else if v}
    <div class="summary">
      <span>{t('demo.steps',{n:demo.plan?.steps.length??0})}</span>
      <span>{t('demo.inputs',{n:demo.plan?.parameters.length??0})}</span>
      <span>{t('demo.questions',{n:demo.plan?.unclear.length??0})}</span>
      {#if demo.live}<kbd>Esc × 2</kbd>{/if}
    </div>
    {#if demo.live}
      <p>{v.repeat===null||!['watching','waiting'].includes(v.status)?label('help.'+v.status):t('demo.again',{n:v.repeat+1})}</p>
    {:else}
      <p>{t(v.status==='replaced'?'demo.replaced':'demo.review')}</p>
    {/if}
    {#if v.steps.length}
      <ol>
        {#each v.steps as step,i}
          {@const skipped=demo.excluded.includes(i)}
          <li data-demo-step={i} class:skipped class:waiting={v.repeat===i&&demo.live}>
            <span class="num">{i+1}</span>
            <div class="fill">
              <small>{t('demo.slot',{n:step.slot})} · {label('role.'+step.role)}</small>
              <b>{label('do.'+step.action)} · {label('target.'+step.target)}</b>
              <p class:warning={unclear(step)}>{label('effect.'+step.effect)}</p>
            </div>
            <div class="actions">
              {#if demo.live}
                <button disabled={demo.busy} data-demo-repeat={i} onclick={()=>demo.edit({edit:'repeat',index:i})}>
                  <Icon name="refresh-cw" size={14}/>{t('demo.repeat')}
                </button>
                <button disabled={demo.busy} data-demo-remove={i} title={t('demo.remove')} aria-label={t('demo.remove')} onclick={()=>demo.edit({edit:'remove',index:i})}><Icon name="x" size={14}/></button>
              {:else}
                <button data-demo-exclude={i} aria-pressed={skipped} onclick={()=>demo.toggle(i)}>
                  <Icon name={skipped?'rotate-ccw':'eye-off'} size={14}/>{t(skipped?'demo.include':'demo.exclude')}
                </button>
              {/if}
            </div>
          </li>
        {/each}
      </ol>
    {/if}
    {#if !demo.live}
      <div class="actions">
        <button class:danger={deleting} data-demo-discard disabled={demo.busy} onclick={()=>{if(deleting&&v)void demo.change({action:'discard',task:v.task});deleting=!deleting}}>
          <Icon name="trash" size={14}/>{t(deleting?'demo.sure':'demo.discard')}
        </button>
        {#if deleting}<button onclick={()=>deleting=false}>{t('field.cancel')}</button>{/if}
      </div>
    {/if}
  {/if}
</section>

<style>
  .show{background:linear-gradient(118deg,#aa88fe0a,transparent 65%),var(--surface);border:1px solid var(--line2);border-radius:20px;
    padding:clamp(14px,1.45vw,23px);margin-bottom:20px;display:grid;gap:15px;min-width:0;font-size:13px}
  header,li,.summary,.actions,.symbol,button,.num{display:flex;align-items:center;gap:9px}
  header,li,.actions,.summary{flex-wrap:wrap}
  .symbol,.num{flex:none;justify-content:center;background:rgba(var(--v-rgb),.14);color:var(--ink-v);border-radius:13px;width:42px;height:42px}
  h2,b{font-size:16px;font-weight:720;letter-spacing:-.025em;margin:0}
  b{font-size:14px;display:block;margin:3px 0}
  p,small,header span,.summary{font-size:12px;line-height:1.55;color:var(--sub);margin:0}
  small{display:block;font-size:11px}
  input,button{border:1px solid var(--line2);border-radius:10px;background:var(--line);color:var(--ink2);font:inherit;
    padding:8px 12px;font-size:12px;min-height:34px;font-weight:640;min-width:0}
  button{justify-content:center;cursor:pointer}
  button:disabled{opacity:.5;cursor:default}
  button:not(:disabled):hover,button[aria-pressed=true]{background:var(--line2);color:var(--ink);border-color:var(--accent)}
  .primary{color:var(--ink-v);background:rgba(var(--v-rgb),.17);border-color:#b596ec38}
  .fill{flex:1;min-width:min(140px,100%);overflow-wrap:anywhere}
  .choices{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(240px,100%),1fr));gap:8px;overflow:auto;max-height:255px}
  .choices button{text-align:left;padding:10px;justify-content:flex-start}
  .choices button span.fill{min-width:0}
  .summary{background:var(--panel);padding:10px 14px;border-radius:12px;gap:8px 20px}
  kbd{color:var(--ink);margin-left:auto}
  .num{min-width:28px;width:28px;height:28px;font-size:12px;border-radius:10px;font-weight:700}
  ol{list-style:none;display:grid;gap:7px;padding:0;margin:0}
  li{background:var(--panel);border:1px solid transparent;border-radius:13px;gap:12px;padding:12px}
  li.waiting{border-color:var(--ink-v)}
  .skipped .fill{opacity:.55;text-decoration:line-through}
  .warning{color:#edb974}
  .live{color:var(--ok)}
  .danger{color:var(--bad-hi)}
</style>

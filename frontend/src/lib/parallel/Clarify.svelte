<script lang="ts">
  import { assignments as a } from './tasks.svelte';
  import Icon from '../Icon.svelte';
  import { t } from '../i18n';
  import type {Page} from '../widgets/board.svelte';
  let {go}:{go:(page:Page)=>void}=$props();
  function navigate(page:Page|null){if(page)go(page)}
</script>

{#if a.note||a.offer&&a.offer.choices.length>1}
  <div class="bar" role="status" data-task-clarify={a.note??'choose'}>
    <div class="mark"><Icon name={a.note==='changed'||a.note==='missing'?'alert':a.offer?'list-checks':'circle-check'} size={18}/></div>
    <div class="body">
      {#if a.offer}
        <strong>{t('parallel.choose')}</strong>
        <small>{t('parallel.chooseHint')}</small>
        <div class="choices">
          {#each a.offer.choices as item,i}
            {#if item.kind!=='game'}
              <button disabled={a.pending} data-choose-report={item.job} onclick={()=>a.pick(i).then(navigate)}>
                <Icon name={item.kind==='project'?'code-xml':'folder'} size={15}/>
                {t(item.kind==='project'?'parallel.checks':'parallel.batch')} · № {item.job}
              </button>
            {/if}
          {/each}
        </div>
      {:else if a.note}
        <strong>{t(`parallel.${a.note}`)}</strong>
        {#if a.selected&&a.selected.target.kind!=='game'}
          <small>{t('job.attempt',{id:a.selected.target.job})} · {t('parallel.rerun')}</small>
        {/if}
      {/if}
    </div>
    {#if a.selected}
      <button data-chosen-open onclick={()=>a.selected&&navigate(a.reveal(a.selected.target))}>
        {t('parallel.open')}<Icon name="arrow-right" size={14}/>
      </button>
    {/if}
    <button class="close" data-task-dismiss aria-label={t('parallel.dismiss')} onclick={()=>a.dismiss()}><Icon name="x" size={14}/></button>
  </div>
{/if}

<style>
  .bar{margin:10px clamp(10px,2.5vw,34px) 2px;padding:12px 14px;display:flex;gap:12px;align-items:center;
    background:color-mix(in srgb,var(--panel),var(--c) 7%);border:1px solid color-mix(in srgb,var(--line),var(--c) 36%);
    border-radius:15px;flex:none;font-size:13px;line-height:1.5}
  .mark{color:var(--ink-v);display:flex;align-self:flex-start;margin-top:3px}
  .body{flex:1;min-width:0;overflow-wrap:anywhere}
  strong,small{display:block}
  small{font-size:12px;color:var(--ink3)}
  button{display:inline-flex;align-items:center;justify-content:center;gap:6px;padding:7px 10px;
    border:1px solid var(--line2);background:var(--line);border-radius:9px;color:inherit;cursor:pointer;font:inherit}
  button:hover{border-color:var(--c)}
  .choices{display:flex;flex-wrap:wrap;gap:6px;margin-top:10px;max-height:20vh;overflow:auto}
  .close{padding:6px;align-self:flex-start;background:transparent;border-color:transparent}
  @media(max-width:720px){.mark{display:none}.bar{gap:5px;padding:8px;font-size:12px}.choices{gap:4px}}
</style>

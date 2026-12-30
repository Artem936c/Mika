<script lang="ts">
  import {onMount,untrack} from 'svelte';
  import {dateLocale} from '../i18n';
  import {History} from './history.svelte';
  import {w} from './paper';
  import Icon from '../Icon.svelte';
  let {tasks=false,disabled=false}:{tasks?:boolean;disabled?:boolean}=$props();
  const h=new History(untrack(()=>tasks));
  const count=$derived(h.rows.filter(row=>row.state==='unknown').length);
  let open=$state(false);
  const date=(value:number)=>new Date(value).toLocaleString(dateLocale(),{dateStyle:'medium',timeStyle:'short'});
  const label=(id:string,params?:Record<string,string|number>)=>w('recovery.'+id,params);
  onMount(()=>{
    void h.read().then(()=>{open=!!count||!!h.messages||!!h.error});
    return ()=>h.close()
  });
</script>

{#if h.rows.length||h.messages||h.error&&h.error!=='stopped'}
  <section class="history" data-recovery>
    <div class="summary">
      <button data-history-list aria-expanded={open} onclick={()=>open=!open}>
        <Icon name="rotate-ccw"/>{label('title')}
        {#if count}<em>{label('remaining',{n:count})}</em>{/if}
        <Icon name={open?'chevron-down':'chevron-right'} size={14}/>
      </button>
      <button class="reset" disabled={disabled||h.busy} title={label('update')} aria-label={label('update')} onclick={()=>h.read()}><Icon name="refresh-cw"/></button>
    </div>
    {#if open}
      {#if h.messages}<div data-unverified-send class="warn" role="status">{label('notice')}</div>{/if}
      {#if h.rows.length}
        <div class="info">{label('scope')}</div>
        <div class="history-rows">
          {#each h.rows as row (row.id)}
            <article data-history={row.id} data-attempt-state={row.state}>
              <div class="columns">
                <div>
                  <strong>{label('attempt',{id:row.id})}</strong>
                  <div class="status">{date(row.at)}{#if row.version} · {label('revision',{n:row.version.revision})}{/if}
                    {#if row.extra} · {label('extra')}{/if}</div>
                </div>
                <span class:warn={row.state==='unknown'}>{label(row.state)}</span>
                {#if row.state==='confirmed'||row.state==='unknown'}
                  <button class="inspect" data-verify={row.id} disabled={disabled||h.busy} onclick={()=>h.check(row.id)}>
                    <Icon name="folder" size={15}/>{label('action')}</button>
                {/if}
              </div>
              {#if !row.current}<div class="status">{label('older')}</div>{/if}
              {#if h.checked?.id===row.id}
                <div data-proof={String(h.checked.same)} class:warn={!h.checked.same} role="status">
                  {label(h.checked.same?'same':'diff')}
                </div>
              {/if}
            </article>
          {/each}
        </div>
      {/if}
      {#if h.error}<div class="warn" role="alert">{w('err.'+h.error)}</div>{/if}
    {/if}
  </section>
{/if}

<style>
  .history{margin:0 0 16px;padding:10px 16px;background:var(--surface);border:1px solid var(--line);border-radius:17px;font-size:14px;line-height:1.48}
  .summary,.columns,.history button{display:flex;align-items:center;gap:9px;flex-wrap:wrap}
  .summary,.columns{justify-content:space-between}
  .history .summary button{background:none;border:0;color:inherit;padding:7px 1px;font:inherit;font-weight:680;cursor:pointer}
  .history .summary button.reset{padding-inline:7px;color:var(--sub)}
  .columns span{margin-left:auto}
  .history .inspect{background:rgba(var(--v-rgb),.12);border:1px solid var(--line);font:inherit;font-weight:620;color:var(--accent);padding:8px 12px;border-radius:11px;cursor:pointer}
  .history button:disabled{opacity:.46;cursor:default}
  .history button:not(:disabled):hover{color:var(--accent);background:var(--line)}
  .info,.status{color:var(--sub);font-size:13px;font-weight:525}
  .info{margin:5px 0 10px;max-width:77ch}
  .history-rows{max-height:320px;overflow:auto;scrollbar-width:thin}
  article{padding:12px 4px 11px 0;border-top:1px solid var(--line);font-size:13px}
  .warn,em{color:color-mix(in srgb,#da9029 68%,var(--ink));font-style:normal}
  [role]{margin-block:7px}
  em{font-size:12px}
  [data-proof=true]{color:color-mix(in srgb,#65c9a3 76%,var(--ink))}
</style>

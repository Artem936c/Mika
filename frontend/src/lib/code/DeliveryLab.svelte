<script lang="ts">
  import {onDestroy,untrack} from 'svelte';
  import {t} from '../i18n';
  import {offerMatches,type Intent,type Offer,type PublishStatus,type Recipient,type RemoteReport} from './publish';

  let {status,invoke,refresh,failed}:{
    status:PublishStatus;
    invoke:<T>(action:string,fields:Record<string,unknown>)=>Promise<T>;
    refresh:()=>Promise<void>;failed:(error:unknown)=>Promise<void>;
  }=$props();
  const source=$derived(status.current?.source);
  const last=$derived(status.last);
  const prior=untrack(()=>status.last?.operation);
  let recipient=$state<Recipient|''>(prior?.address==='local://mika/first'?'first':prior?.address==='local://mika/second'?'second':'');
  let branch=$state(untrack(()=>prior?.kind==='push'?prior.destination:prior?.source ?? source?.name ?? ''));
  let review=$state(false);
  let target=$state<'main'|'stable'>('main');
  let title=$state('');
  let body=$state('');
  let lose=$state(false);
  let offer=$state.raw<Offer|null>(null);
  let busy=$state(false);
  let left=false;
  const intent=$derived.by(():Intent|null=>{
    if(!recipient || !branch || !source || last?.state==='unknown')return null;
    const route={recipient,branch,lose_reply:lose};
    if(!review)return {kind:'push',...route};
    if(!title.trim() || !body.trim() || !status.pushes)return null;
    return {kind:'pull_request',...route,target,title,body};
  });

  async function prepare(){
    const request=intent;
    const edition=status.current;
    if(!request || !edition || busy)return;
    busy=true;
    try{
      const result=await invoke<Offer>('offer',{profile:status.profile,intent:request});
      if(left)return;
      if(!offerMatches(edition,request,result))throw 'changed';
      offer=result;
    }catch(error){if(!left)await failed(error);}
    finally{busy=false;}
  }
  async function decide(approved:boolean){
    const shown=offer;
    const edition=status.current;
    if(!shown || !edition || busy || !intent || !offerMatches(edition,intent,shown))return;
    busy=true;
    offer=null;
    try{
      const result=await invoke<RemoteReport>('confirm',{
        profile:status.profile,ticket:shown.ticket,intent:shown.intent,approved
      });
      if(left)return;
      if(!offerMatches(edition,shown.intent,{...shown,operation:result.operation}) ||
         (approved && result.state==='declined') || (!approved && result.state!=='declined'))throw 'unconfirmed';
      await refresh();
    }catch(error){if(!left)await failed(error);}
    finally{busy=false;}
  }
  async function reconcile(){
    if(last?.state!=='unknown' || busy)return;
    busy=true;
    try{
      await invoke<RemoteReport>('reconcile',{});
      if(!left)await refresh();
    }catch(error){if(!left)await failed(error);}
    finally{busy=false;}
  }
  onDestroy(()=>left=true);
</script>

<article data-delivery>
  <p>{t('publish.offline')}</p>
  {#if last && !offer}
    <div class="record" data-lab-report>
      <small>{t(`publish.${last.operation.kind}`)} · {last.operation.address}</small>
      <b role="status" class:warn={last.state==='unknown' || last.state==='conflict'}>{t(`publish.${last.state}`)}</b>
      <code>{last.operation.source} → {last.operation.kind==='push'?last.operation.destination:last.operation.target}</code>
      <small>{t('project.version')} · {last.operation.change.version.slice(0,12)}</small>
      {#if last.state==='unknown'}
        <button class="bt compact" data-lab-reconcile onclick={reconcile} disabled={busy}>{t('publish.reconcile')}</button>
      {:else}
        <small>{t('publish.counts',{pushes:status.pushes,requests:status.requests})}</small>
      {/if}
    </div>
  {/if}
  {#if !source}
    <p class="warn">{t('publish.need_commit')}</p>
  {:else if offer}
    {@const op=offer.operation}
    <section class="record" data-lab-offer>
      <b>{t(`publish.${op.kind}`)} · {op.address}</b>
      <code>{op.source} → {op.kind==='push'?op.destination:op.target}</code>
      {#if op.kind==='pull_request'}
        <strong><bdi>{op.title}</bdi></strong>
        <pre><bdi>{op.body}</bdi></pre>
      {/if}
      <small>{t('publish.commits')}</small>
      {#each op.change.commits as id}<code>{id}</code>{/each}
      <small>{t('publish.scope')}</small>
      {#each op.change.files as file}<code><bdi>{file}</bdi></code>{/each}
      <details>
        <summary>{t('project.version')} · {op.change.version.slice(0,12)}</summary>
        <code>{op.change.version}</code>
        <small>{t('changes.parent')}</small>
        <code>{op.change.parent}</code>
        <small>{t('changes.tree')}</small>
        <code>{op.change.tree}</code>
      </details>
      <p>{t(op.kind==='push'?'publish.separate':'publish.no_merge')}</p>
      {#if offer.intent.lose_reply}<small>{t('publish.lost')}</small>{/if}
      <div class="links">
        <button class="bt compact" data-lab-decline onclick={()=>decide(false)} disabled={busy}>{t('publish.close')}</button>
        <button class="bt pri compact" data-lab-confirm onclick={()=>decide(true)} disabled={busy}>
          {t(op.kind==='push'?'publish.confirm_push':'publish.confirm_pr')}
        </button>
      </div>
    </section>
  {:else if last?.state!=='unknown'}
    <div class="links">
      <button class="pick" disabled={busy} aria-pressed={!review} onclick={()=>review=false}>{t('publish.push')}</button>
      <button class="pick" disabled={busy||!status.pushes} aria-pressed={review} onclick={()=>review=true}>{t('publish.pull_request')}</button>
    </div>
    <label>{t('publish.address')}
      <select disabled={busy} bind:value={recipient}>
        <option value="">{t('publish.address')}</option>
        <option value="first">local://mika/first</option>
        <option value="second">local://mika/second</option>
      </select>
    </label>
    <label>{t('publish.destination')}
      <input disabled={busy} type="text" maxlength="96" spellcheck={false} bind:value={branch}/>
    </label>
    {#if review}
      <label>{t('publish.target')}
        <select disabled={busy} bind:value={target}>
          <option value="main">main</option>
          <option value="stable">stable</option>
        </select>
      </label>
      <label>{t('publish.title')}<input disabled={busy} type="text" maxlength="160" bind:value={title}/></label>
      <label>{t('publish.body')}<textarea disabled={busy} maxlength="2048" rows="3" bind:value={body}></textarea></label>
    {/if}
    <label class="loss"><input type="checkbox" disabled={busy} bind:checked={lose}/>{t('publish.lost')}</label>
    <button class="bt compact" data-lab-prepare onclick={prepare} disabled={busy || !intent}>
      {t(review?'publish.prepare_pr':'publish.prepare_push')}
    </button>
  {/if}
</article>

<style>
  article { color:var(--ink2); min-width:0; overflow-wrap:anywhere; }
  p,details { margin:6px 0; }
  .record { border:1px solid var(--line2); border-radius:10px; padding:7px 10px; margin:6px 0; }
  .links,.loss { display:flex; flex-wrap:wrap; align-items:center; gap:7px; margin:6px 0; }
  .pick { font:inherit; cursor:pointer; color:var(--ink2); background:none; border:0; padding:5px 8px; border-radius:7px; }
  .pick[aria-pressed=true] { color:var(--ink-v); background:rgba(var(--v-rgb),.12); }
  .pick:disabled { opacity:.5; cursor:default; }
  .compact { font-size:12px; padding:7px 10px; }
  b,strong,small,code { display:block; margin:3px 0; }
  b,strong { color:var(--ink); font-weight:650; }
  small { color:var(--mute); font-size:11px; }
  code,pre { max-width:100%; font:11px/1.5 Consolas,'Cascadia Code',monospace; user-select:text; white-space:pre-wrap; }
  summary { cursor:pointer; color:var(--ink-v); }
  .warn { color:var(--warn); }
  label:not(.loss) { display:grid; gap:4px; margin:5px 0; color:var(--ink2); }
  input[type=text],select,textarea { width:100%; min-width:0; box-sizing:border-box; font:inherit; color:var(--ink); background:rgba(0,0,0,.1); border:1px solid var(--line2); border-radius:8px; padding:6px 9px; }
  textarea { resize:vertical; min-height:55px; }
  input[type=checkbox] { margin:0; width:15px; height:15px; accent-color:var(--v); }
</style>

<script lang="ts">
  import Sheet from './Sheet.svelte';
  import Icon from '../Icon.svelte';
  import {t} from '../i18n';
  import {inbox as box} from './inbox.svelte';
  import {clockAt} from './day';
  import {groupRows,freshRow,provider,fault,label,type Provider} from './inbox';
  import InboxMessage from './InboxMessage.svelte';
  import type {Tab} from './board.svelte';

  let {settings}:{settings:(p:Tab)=>void}=$props();
  let app=$state(''),send=$state(false);
  const v=$derived(box.data?.view??null),c=$derived(box.data?.choices);
  const channels:Provider[]=['telegram','outlook'];
  const groups=$derived(groupRows(v,box.onlyOpen));
  const group=$derived(groups.find(g=>g.some(r=>r.id===box.selected))??groups[0]);
  const row=$derived(group?.find(r=>r.id===box.selected)??group?.[0]);
  const feed=(slot:number)=>v?.feeds.find(s=>s.slot===slot);
  const link=$derived(v?.links.find(pair=>pair.includes(row?.id)));
  const other=$derived(freshRow(v,link?.find(id=>id!==row?.id)??null));
  function configure(tab:Tab){box.close();settings(tab);}
  function filter(onlyOpen:boolean){box.onlyOpen=onlyOpen;box.select(null);}
  function tab(sources:boolean){box.sources=sources;box.original=null;box.error='';}
</script>

<Sheet title={t('board.inbox')} wide onclose={()=>box.close()}>
  <section class="review" aria-busy={box.busy}>
    {#if box.error}
      <div role="alert" class="warning">{box.error}
        <button class="text" onclick={()=>configure('tools')}>{t('inb.tools')}</button>
      </div>
    {/if}
    {#if !v||!c}
      <div class="intro">
        <div class="lead"><Icon name="inbox" size={23}/></div>
        <h2>{t('inb.pick')}</h2>
        <p>{t('inb.intro')}</p>
        <div class="boundary"><Icon name="shield-check" size={17}/><p>{t('inb.bound')}</p></div>
        <div class="row">
          <button data-begin-review class="primary" disabled={box.busy} onclick={()=>box.run({action:'begin'})}>{t('inb.start')}<Icon name="arrow-right" size={15}/></button>
          <button class="text" onclick={()=>configure('permissions')}>{t('home.privacy')}</button>
        </div>
      </div>
    {:else}
      <div class="row tools">
        {#if box.sources}
          <button data-list-review class="primary" disabled={!v.feeds.length} onclick={()=>tab(false)}><Icon name="arrow-left" size={14}/>{t('inb.overview')}</button>
          <span>{t('inb.sourcesCount',{n:v.feeds.length})}</span>
        {:else}
          <div class="filter">
            <button aria-pressed={box.onlyOpen} onclick={()=>filter(true)}>{t('inb.count',{n:groupRows(v,true).length})}</button>
            <button aria-pressed={!box.onlyOpen} onclick={()=>filter(false)}>{t('inb.all')}</button>
          </div>
          <button data-review-sources class="text" onclick={()=>tab(true)}>{t('inb.sourcesCount',{n:v.feeds.length})}</button>
          <button class="text" disabled={box.busy} title={t('inb.refresh')} aria-label={t('inb.refresh')} onclick={()=>box.run({action:'refresh'})}><Icon name="refresh-cw" size={16}/></button>
        {/if}
        <button class="end" data-end-review onclick={()=>box.end()}>{t('inb.stop')}</button>
      </div>
      {#if box.sources}
        <div class="choice-list">
          {#each channels as channel}
            {@const tg=channel==='telegram'}
            <article class="provider">
              <h3><i class:tg></i>{provider(channel)}</h3>
              <p>{tg?t('inb.telegram'):t('inb.mail')}</p>
              {#if tg}
                <div class="row">
                  <button disabled={box.busy} data-pick-telegram onclick={()=>box.run({action:'browse',provider:channel})}>{t('inb.chats')}</button>
                  <button class="text" onclick={()=>configure('extensions')}>{t('inb.owner')}</button>
                </div>
              {:else if c.mail}
                <strong><bdi>{c.mail}</bdi></strong>
                <span>{c.writable?t('inb.write'):t('inb.read')}</span>
                <div class="row">
                  <button disabled={box.busy} data-pick-outlook onclick={()=>box.run({action:'browse',provider:channel})}>{t('inb.folder')}</button>
                  <button class="text" disabled={box.busy} onclick={()=>box.run({action:'disconnect',provider:channel})}>{t('inb.disconnect')}</button>
                </div>
              {:else if c.code}
                <p>{t('inb.device')}</p>
                <code>{c.code.value}</code>
                <small>{t('inb.expires',{n:c.code.seconds})}</small>
                <button disabled={box.busy} onclick={()=>box.run({action:'disconnect',provider:channel})}>{t('inb.cancel')}</button>
              {:else}
                {#if c.error}<p class="warning">{fault(c.error)}</p>{/if}
                <label>{t('inb.app')}
                  <input data-auth-client autocomplete="off" spellcheck="false" type="text" maxlength="36" bind:value={app} placeholder="xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx"/>
                </label>
                <label class="grant"><input type="checkbox" bind:checked={send}/>{t('inb.permission')}</label>
                <button data-connect-mail disabled={box.busy||!app.trim()} onclick={()=>box.run({action:'connect',application:app.trim(),send})}>{t('inb.consent')}</button>
              {/if}
              {#if c.list.some(candidate=>candidate.provider===channel)}
                <div class="picker">
                  {#each c.list.filter(candidate=>candidate.provider===channel) as choice (choice.id)}
                    <div class="item">
                      <div>
                        <bdi>{choice.title}</bdi>
                        <small><bdi>{choice.account}</bdi>{#if tg} · {choice.group?t('inb.group'):t('inb.person')}{/if}</small>
                      </div>
                      {#if choice.children}
                        <button class="text" disabled={box.busy} title={t('inb.inside')} aria-label={t('inb.inside')} onclick={()=>box.run({action:'browse',provider:channel,parent:choice.id})}><Icon name="chevron-right" size={16}/></button>
                      {/if}
                      <button disabled={box.busy} data-choose={choice.id} onclick={()=>box.run({action:'select',id:choice.id})}>{t('inb.choose')}</button>
                    </div>
                  {/each}
                  {#if c.partial}<small>{t('inb.incomplete')}</small>{/if}
                </div>
              {/if}
            </article>
          {/each}
        </div>
        {#each v.feeds as src (src.slot)}
          <div class="item connected">
            <i class:tg={src.provider==='telegram'}></i>
            <div>
              <bdi>{src.label}</bdi>
              <small>{provider(src.provider)} · <bdi>{src.account}</bdi> · {label(src.state)} {src.sampled?clockAt(src.sampled):''}{src.partial?' · '+t('inb.incomplete'):''}</small>
            </div>
            <button disabled={box.busy} data-revoke={src.slot} onclick={()=>box.run({action:'remove',slot:src.slot})}>{t('inb.forget')}</button>
          </div>
        {/each}
        <small>{t('inb.bound')}</small>
      {:else}
        {#if v.feeds.some(s=>s.state==='unavailable')}
          <p class="warning">{t('inb.missing',{n:v.feeds.filter(s=>s.state==='unavailable').length})}</p>
        {/if}
        {#if v.draft&&v.draft.id!==row?.id&&freshRow(v,v.draft.id)}
          <button class="text" onclick={()=>{box.onlyOpen=false;box.select(v?.draft?.id??null)}}>{t('inb.otherDraft')}<Icon name="arrow-right" size={14}/></button>
        {/if}
        {#if group&&row}
          {@const current=feed(row.slot)}
          <div class="body">
            <div class="groups">
              {#each groups as g (g[0].group)}
                {@const first=g[0]}
                <button data-question aria-pressed={g===group} onclick={()=>box.select(first.id)}>
                  <div class="line"><bdi>{first.author}</bdi><small>{clockAt(first.at)}</small></div>
                  <span><bdi>{first.subject||first.text}</bdi></span>
                  <small>{g.length>1?t('inb.both'):provider(feed(first.slot)?.provider??'telegram')} · {label('reason.'+first.reason)}</small>
                </button>
              {/each}
            </div>
            <div class="reading">
              {#if group.length===2}
                <div class="row">
                  {#each group as message}
                    <button data-source-message={message.id} aria-pressed={message.id===row.id}
                      onclick={()=>box.select(message.id)}>{provider(feed(message.slot)?.provider??'telegram')}</button>
                  {/each}
                  <button class="text" disabled={box.busy} onclick={()=>box.run({action:'link',left:group[0].id,right:group[1].id,together:false})}>{t('inb.split')}</button>
                </div>
              {/if}
              {#if current}
                {#key row.id}<InboxMessage {row} scope={current}/>{/key}
              {/if}
              {#if other}
                <div class="suggest">
                  <strong>{t('inb.suggest')}</strong>
                  <p>{provider(feed(other.slot)?.provider??'telegram')} · <bdi>{other.author}</bdi></p>
                  <bdi>{other.text}</bdi>
                  <small>{t('inb.check')}</small>
                  <button data-confirm-pair disabled={box.busy} onclick={()=>box.run({action:'link',left:row.id,right:other.id,together:true})}>{t('inb.confirm')}</button>
                </div>
              {/if}
            </div>
          </div>
        {:else}
          <div class="blank"><Icon name="inbox" size={24}/>{!v.feeds.length?t('inb.noSource'):box.onlyOpen?t('inb.empty'):t('inb.anyEmpty')}</div>
        {/if}
        {#if v.feeds.some(s=>s.partial)}<small>{t('inb.incomplete')}</small>{/if}
      {/if}
    {/if}
  </section>
</Sheet>

<style>
  .review{display:grid;gap:16px;min-width:0;grid-template-columns:minmax(0,1fr);font-size:13px;line-height:1.5;overflow-wrap:anywhere}
  .review :global(*){box-sizing:border-box;min-width:0}
  .review :global(button),.review :global(.row),.line,.item,.provider h3,.boundary,.filter,.review :global(.head){display:flex;align-items:center;gap:8px}
  .review :global(.row){flex-wrap:wrap}
  .review :global(button){cursor:pointer;border-radius:10px;color:var(--ink);background:var(--line);border:1px solid transparent;padding:7px 11px;font:inherit;line-height:1.35;font-weight:590;justify-content:center;transition:background .12s}
  .review :global(button.text){padding:6px 3px;color:var(--ink2);background:transparent}
  .review :global(button:not(:disabled):hover){background:var(--line2);color:var(--ink)}
  .review :global(button.primary){background:#c4b7ff;color:#21193c}
  .review :global(button.primary:hover){background:#d0c5ff;color:#21193c}
  .review :global(button:disabled){opacity:.48;cursor:default}
  .review :global(button[aria-pressed="true"]){background:color-mix(in srgb,#b39df9 15%,transparent);border-color:color-mix(in srgb,#bba8ff 28%,transparent)}
  .review :global(p),h2,h3{margin:0}
  .review :global(small){display:block;font-size:12px;color:var(--sub)}
  .review :global(.warning){color:#ffbe83}
  .review :global(label){display:grid;gap:6px;color:var(--ink2)}
  .review :global(label.grant){display:flex;align-items:center}
  .review :global(input[type="checkbox"]){accent-color:#b9a5ff}
  .review :global(input:not([type="checkbox"])),.review :global(textarea){display:block;color:var(--ink);border:1px solid var(--line2);border-radius:10px;background:color-mix(in srgb,var(--fill) 70%,#000);padding:9px 10px;font:inherit;width:100%;resize:vertical}
  .tools{border-bottom:1px solid var(--line);padding-bottom:13px}
  .review button.end{background:transparent;color:var(--ink2);border:1px solid var(--line2);margin-left:auto}
  .filter{gap:4px}
  .review .filter button{background:none}
  .intro,.provider,.suggest,.review :global(.message),.review :global(.paper),.reading{display:grid;grid-template-columns:minmax(0,1fr);align-content:start;gap:12px}
  .intro{max-width:548px;padding:20px 0 36px;justify-self:center;gap:18px}
  .intro h2{font-weight:620;font-size:22px;letter-spacing:-.025em}
  .lead{height:44px;width:44px;display:grid;place-items:center;background:#a789ff21;color:#bba8ff;border-radius:14px}
  .boundary,.suggest,.review :global(.paper){background:var(--line);border-radius:14px;padding:14px}
  .boundary{gap:12px;align-items:flex-start;color:var(--ink2)}
  .boundary :global(svg){flex-shrink:0}
  .intro>p,.provider p,.suggest p{color:var(--ink2)}
  .intro>p{font-size:15px}
  .choice-list,.body{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:14px;align-items:start}
  .provider,.reading{padding:16px;border:1px solid var(--line2);border-radius:16px}
  .provider h3{font-size:16px}
  i{flex:none;width:8px;height:8px;background:#baabfb;border-radius:100%}
  i.tg{background:#78bffd}
  .item{padding:10px 0;gap:6px;border-top:1px solid var(--line)}
  .connected{padding:9px 12px;gap:12px;background:var(--line);border:0;border-radius:13px}
  .item>div{flex:1}
  .picker{max-height:216px;overflow:auto}
  code{user-select:text;padding:8px;text-align:center;letter-spacing:.09em;font-size:19px;background:var(--line)}
  .body{grid-template-columns:minmax(0, .85fr) minmax(0, 1.38fr);gap:16px}
  .groups{display:grid;gap:7px;max-height:402px;overflow:auto;align-content:start}
  .groups button{padding:13px;text-align:left;align-items:start;flex-direction:column;gap:6px;background:transparent}
  .line,.review :global(.head){justify-content:space-between;width:100%}
  .line bdi{overflow:hidden;white-space:nowrap;text-overflow:ellipsis}
  .line small{flex-shrink:0}
  .groups span{display:-webkit-box;overflow:hidden;-webkit-box-orient:vertical;-webkit-line-clamp:2;line-clamp:2;font-weight:420;color:var(--ink2)}
  .groups small{font-weight:450}
  .review :global(.head span){color:#baa6ff;font-size:12px;font-weight:620}
  .reading :global(strong){font-size:14px}
  .review :global(.quote){line-height:1.55;white-space:pre-wrap;font-size:14px;user-select:text;overflow:auto;max-height:240px}
  .review :global(.paper){border:1px solid var(--line);gap:11px}
  .review :global(.paper .quote){color:var(--ink)}
  .suggest{gap:9px}
  .blank{min-height:200px;display:grid;place-content:center;justify-items:center;gap:12px;color:var(--sub)}
  @media(max-width:730px){
    .choice-list,.body{grid-template-columns:minmax(0,1fr)}
    .groups{display:flex;max-height:141px;overflow-x:auto}
    .groups button{width:76%;min-width:215px;flex-shrink:0}
    .intro{padding:6px 0}
  }
</style>

<script lang="ts">
  import {t} from '../i18n';
  import Sheet from './Sheet.svelte';
  import Icon from '../Icon.svelte';
  import {music} from './player.svelte';
  import {canAdjust} from './player';
  const row=$derived(music.row),players=$derived(music.view?.players??[]);
  const controls=$derived(!music.busy && row?.transport);
</script>
<Sheet wide title={t('player.title')} onclose={()=>music.close()}>
  <div class="player" aria-busy={music.busy}>
    <div class="headline">
      <strong>{t('player.choose')}</strong>
      <button class="tiny" aria-label={t('live.update')} disabled={music.busy} onclick={()=>music.refresh()}><Icon name="refresh-cw" size={16}/></button>
    </div>
    {#if music.error}<div role="alert" class="warn">{t(music.error)}</div>{/if}
    {#if players.length}
      <div class="pair">
        <div class="choices">
          {#each players as item,i}
            <button data-stream={i} aria-pressed={i===music.selected} disabled={music.busy} onclick={()=>music.choose(i)}>
              <i style:color={['#c2affe','#79dbc0','#92c4ff'][i%3]}><Icon name="music" size={20}/></i>
              <span class="track"><b>{item.app}</b><small>{item.title||t('player.noTrack')}</small></span>
              {#if item.playing}
                <span class="bars" aria-hidden="true">{#each [6,16,11,20,8] as n}<span style:height={n+'px'}></span>{/each}</span>
              {:else}
                <Icon name="pause" size={15}/>
              {/if}
            </button>
          {/each}
          <small class="hint"><Icon name="mic" size={16}/>{t('player.voice')}</small>
        </div>
        <div class="listening">
          {#if row}
            <div class="song">
              <strong>{row.title||t('player.noTrack')}</strong>
              <small>{[row.artist,row.app].filter(Boolean).join(' · ')}</small>
            </div>
            <div class="buttons">
              <button data-media="previous" aria-label={t('player.prev')} disabled={!controls} onclick={()=>music.act({action:'transport',command:'previous'})}>
                <svg viewBox="0 0 22 22" aria-hidden="true"><path d="M4 4h2v14H4zm14 0L7 11l11 7z"/></svg>
              </button>
              <button class="primary" data-media={row.playing?'pause':'play'} aria-label={t(row.playing?'player.pause':'player.play')} disabled={!controls}
                onclick={()=>music.act({action:'transport',command:row!.playing?'pause':'play'})}><Icon name={row.playing?'pause':'play'} size={20}/></button>
              <button data-media="next" aria-label={t('player.next')} disabled={!controls} onclick={()=>music.act({action:'transport',command:'next'})}>
                <svg viewBox="0 0 22 22" aria-hidden="true"><path d="M16 4h2v14h-2zM4 4l11 7-11 7z"/></svg>
              </button>
            </div>
            {#if !row.transport}<small data-shared class="warn">{t('player.multiple')}</small>
            {:else if row.level===null||row.muted}<small data-shared>{t(row.muted?'player.muted':'player.noMixer')}</small>
            {:else}
              <label><span>{t('player.volume')}<output>{music.level}%</output></span>
                <input type="range" data-music-level min="0" max="100" step="1" disabled={music.busy} bind:value={music.level}/>
              </label>
              <div class="line">
                <small>{t('player.from',{n:row.level})}</small>
                <button disabled={music.busy||!canAdjust(row,music.level,false)}
                  onclick={()=>music.act({action:'volume',percent:music.level})}>{t('player.set')}</button>
              </div>
              <button class="primary" data-start-call disabled={music.busy||!canAdjust(row,music.level,true)}
                onclick={()=>music.act({action:'call',percent:music.level})}>
                <Icon name="headphones" size={16}/>{t('player.call')}
              </button>
              <small>{t('player.why')}</small>
            {/if}
          {:else}
            <Icon name="headphones" size={47}/>
            <b>{t('player.choose')}</b>
          {/if}
        </div>
      </div>
    {:else if !music.error}
      <div class="empty"><Icon name="music" size={28}/>{t(music.busy?'live.working':'player.silent')}</div>
    {/if}
  </div>
</Sheet>
<style>
  .player{container-type:inline-size;display:flex;flex-direction:column;gap:14px;font-size:13px}
  .headline,.line,.buttons,.hint,label>span,button,.bars,.empty{display:flex;align-items:center;gap:10px}
  .headline,.line,label>span{justify-content:space-between}
  .headline strong{font-weight:530;color:var(--sub)}
  button{border:1px solid var(--line);padding:9px 13px;font-weight:550;min-width:0;border-radius:11px;background:#ffffff05;
    justify-content:center;line-height:1.45;color:var(--ink);cursor:pointer}
  button:disabled{opacity:.45;cursor:default}
  button:not(:disabled):hover{background:var(--line2)}
  :is(button,input):focus-visible{outline:2px solid var(--accent);outline-offset:3px}
  .player :global(svg){flex:none}
  .tiny{padding:7px}
  .pair{display:grid;grid-template-columns:minmax(0,1fr) minmax(0,1.25fr);gap:18px;align-items:start}
  .choices,.song,.track,.listening,label{display:flex;flex-direction:column;gap:9px;min-width:0}
  .choices button{justify-content:initial;gap:13px;text-align:left;padding:13px 15px;border-radius:14px}
  .choices button[aria-pressed=true]{background:rgba(var(--v-rgb),.12);border-color:rgba(var(--v-rgb),.43);color:var(--accent)}
  .choices i{display:grid;place-items:center;background:color-mix(in srgb,currentColor 11%,transparent);border-radius:11px;width:42px;height:42px;flex:none}
  .track{flex:1;gap:2px}
  .track>*{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
  .bars{gap:2px}
  .bars span{display:block;width:2px;background:currentColor;border-radius:2px}
  small{font-size:12px;line-height:1.52;color:var(--sub)}
  .hint{align-items:flex-start;margin:10px}
  .listening,.empty{justify-content:center;text-align:center;align-items:center;background:radial-gradient(ellipse at top,rgba(var(--v-rgb),.16),transparent 66%),var(--panel);
    border:1px solid var(--line);padding:24px;border-radius:17px;gap:16px;min-height:230px;overflow-wrap:anywhere}
  .listening{align-items:stretch}
  .listening>:global(svg){align-self:center;color:var(--accent)}
  .song{gap:5px}
  .song strong{font-size:19px;font-weight:625;letter-spacing:-.02em}
  .listening>small{text-align:left}
  .buttons{justify-content:center}
  .buttons button{width:44px;height:44px;padding:0;border-radius:50%}
  .buttons .primary{width:50px;height:50px;background:var(--accent);color:var(--panel)}
  .buttons svg{width:21px;height:21px;fill:currentColor}
  .buttons button:not(:disabled):hover{color:var(--ink)}
  .primary{background:var(--v-deep);color:var(--on-v);border-color:transparent}
  .primary:not(:disabled):hover{background:var(--v-mid)}
  label{border-top:1px solid var(--line);padding-top:14px}
  output{font-weight:610;color:var(--accent);font-variant-numeric:tabular-nums}
  input{accent-color:var(--accent);width:100%;margin:0;cursor:pointer}
  .line{margin-top:-6px}
  .line button{padding:5px 10px;font-size:12px}
  .warn{color:#f4c688}
  @container(max-width:620px){.pair{grid-template-columns:minmax(0,1fr)}.choices button{padding:8px}.listening{padding:16px;min-height:120px}.hint{display:none}}
</style>

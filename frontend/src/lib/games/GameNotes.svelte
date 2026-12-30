<script lang="ts">
  import {tick} from 'svelte';
  import Avatar from '../Avatar.svelte';
  import Icon from '../Icon.svelte';
  import {desk} from '../widgets/board.svelte';
  import {gameName,placeName,g,practice,elapsed,line,landmark} from './game';
  import {games as s} from './session.svelte';
  import Checkpoint from './Checkpoint.svelte';
  import GamePicker from './GamePicker.svelte';
  import GameArea from './GameArea.svelte';
  import GameProof from './GameProof.svelte';
  import harbor from '../../assets/harbor.webp';
  import './game.css';

  let reactions=$state(true);
  let editing=$state<number>();
  let v=$derived(s.view);
  let picking=$derived(!!v&&editing===v.task);
  let run=$derived(s.active??practice('1'));
  let lesson=$derived(run.key.practice);
  let notes=$derived(v?.saved?.notes);
  let art=$derived(lesson&&(!s.active||!!v?.seen));
  let mark=$derived(art&&s.response==='hint'&&v?.hint?.origin==='practice'?v.hint.depth:null);
  let pinned=$derived(!!desk.visible.find(r=>r.key==='game')?.pinned);
  let hint=$derived(v?.hint&&s.response==='hint'?v.hint:null);
  let prompt=$state<HTMLElement>();

  function toggle(){
    if(!pinned)desk.place({type:'add',key:'game'});
    desk.place({type:'patch',key:'game',size:'L',pinned:!pinned});
  }
  function choose(){
    editing=picking?undefined:v?.task;
    if(picking)void tick().then(()=>document.querySelector('[data-game-form]')?.scrollIntoView({block:'nearest'}));
  }
  $effect(()=>{
    if(s.leaving||v?.offer||v?.evidence?.ticket||s.choices)prompt?.scrollIntoView({block:'nearest'});
  });
</script>

<div class="gn" data-games>
  <div class="gn-top gn-row">
    <h1>{g('page')}</h1>
    <div class="gn-wrap">
      <small class="gn-tag"><Icon name="shield-check" size={15}/>{g('input')}</small>
      {#if s.active}
        <button class="gn-control" data-game-pin aria-pressed={pinned} onclick={toggle} title={pinned?g('pinned'):g('pin')}>
          <Icon name="picture-in-picture-2"/>{g(pinned?'unpin':'pin')}</button>
        <button class="gn-control" data-game-end disabled={s.busy||!!s.leaving} onclick={()=>s.start('end')}><Icon name="square" size={12}/>{g('end')}</button>
      {/if}
    </div>
  </div>
  {#if s.error}
    <div role="alert" data-game-error={s.error} class="gn-warning gn-row">
      {g('err.'+s.error)}<button class="gn-text" onclick={()=>s.error=''} aria-label={g('cancel')}>×</button>
    </div>
  {/if}
  <div class="gn-grid">
    <div class="gn-left">
      {#if s.choices&&!s.leaving}
        <GameArea/>
      {:else}
      <div class="gn-stage" data-game-stage class:gn-art={art}>
        {#if art}
          <svg viewBox="0 0 1536 1024" preserveAspectRatio="xMidYMid slice" class="gn-land" aria-hidden="true">
            <image href={harbor} width="1536" height="1024"/>
            {#if mark}
              <g transform={mark==='nudge'?'translate(986,633)':'translate(1423,640)'} data-game-mark={mark}>
                <circle r="58" stroke="#ffe5bf" stroke-width="3" fill="#fff5a829"/>
                <circle r="78" stroke="#ffd59185" stroke-width="3" fill="none"/>
                <circle r="11" fill="#fff9df"/>
              </g>
            {/if}
          </svg>
        {/if}
        <div class="gn-stage-head gn-row">
          <span><Icon name={lesson?'sparkles':'gamepad-2'}/>{lesson?g('practice'):run.key.profile}</span>
          {#if v}<span><Icon name="timer" size={15}/>{elapsed(s.time)}</span>{/if}
        </div>
        {#if v?.evidence}<GameProof evidence={v.evidence} seconds={s.seconds}/>{/if}
        <div class="gn-stage-copy">
          <div>{g('chapter',{n:run.scene.chapter})} <i>·</i> {placeName(run)}</div>
          <h2>{gameName(run.key)}</h2>
          <div class="gn-wrap">
            {#if lesson}
              {#each ['1','2'] as n}
                <button data-game-practice={n} class:gn-selected={s.active&&run.key.slot===n}
                  disabled={s.busy||!!s.leaving||!!s.active&&run.key.slot===n}
                  onclick={()=>s.start(practice(n))}>{g('slotN',{n})}
                  <Icon name={s.active&&run.key.slot===n?'circle-check':'play'} size={13}/></button>
              {/each}
            {:else}
              <span>{g('slotN',{n:run.key.slot})}</span>
              <button data-game-switch onclick={choose}><Icon name="chevrons-up-down"/>{g('change')}</button>
            {/if}
          </div>
        </div>
      </div>
      <section class="gn-panel gn-chat">
        <div class="gn-dialogue">
          {#if reactions}<div class="gn-face"><Avatar view="head" size={48} emotion={v?.offer?'think':hint?'wink':s.response==='recap'?'joy':'neutral'}/></div>{/if}
          <div class="gn-message" role="status" aria-live="polite">
            {#if !v}
              <h3>{g('pick')}</h3>
              <p>{g('intro')}</p>
            {:else if v.evidence?.ticket}
              <small>{g('verifyTitle')}</small>
              <p data-game-candidate>{v.evidence.probe.label||g('cue.'+v.evidence.cue)}</p>
            {:else if s.response==='recap'}
              <small>{g('saved')}</small>
              <p data-game-recap>{notes?[notes.goal,notes.text,notes.cue&&g('cue.'+notes.cue)].filter(Boolean).join(' · '):g('empty')}</p>
              {#if v.seen}
                <small>{g(lesson?'origin.practice':'origin.screen')}</small><p>{g('seen',{cue:landmark(v)})}</p>
              {/if}
            {:else if hint}
              <small>{g('origin.'+hint.origin)} · {g(hint.depth==='next'?'step':'hint')}</small>
              <p data-game-reply={hint.origin}>{line(hint,v.evidence)}</p>
            {:else}
              <small><Icon name="shield-check" size={14}/>{g('gentle')}</small>
              <p>{v.seen&&!lesson?g('seen',{cue:landmark(v)}):g('ready')}</p>
            {/if}
          </div>
          <button class="gn-round" data-reactions title={g(reactions?'anim':'calm')} aria-label={g('anim')} aria-pressed={reactions} onclick={()=>reactions=!reactions}>
            <Icon name={reactions?'sparkles':'bell-off'}/>
          </button>
        </div>
        {#if v}
          <div bind:this={prompt}>
            {#if s.leaving}
              <div class="gn-warning" data-game-leave>
                <b>{g('leave')}</b>
                <div class="gn-wrap">
                  <button class="gn-primary" disabled={s.busy||!s.hasNote} data-game-keep onclick={()=>s.continueWith('save')}>{g('save')}</button>
                  <button disabled={s.busy} data-game-discard onclick={()=>s.continueWith('discard')}>{g('discard')}</button>
                  <button class="gn-text" onclick={()=>s.continueWith('return')}>{g('cancel')}</button>
                </div>
              </div>
            {:else if v.offer}
              <div class="gn-warning" data-game-confirm>
                <b>{g('deeper')}</b><p>{g('depthHelp')}</p>
                <div class="gn-wrap">
                  <button class="gn-primary" disabled={s.busy} onclick={()=>s.act('cancel')}>{g('no')}</button>
                  <button data-game-once disabled={s.busy} onclick={()=>s.act('confirm',{once:v?.offer})}>{g('once')}</button>
                </div>
              </div>
            {:else if v.evidence?.ticket}
              <div data-game-verify-panel class="gn-warning">
                <p>{g('verifyHelp')}</p>
                <div class="gn-wrap">
                  <button data-game-verify class="gn-primary" disabled={s.busy} onclick={()=>s.act('verify',{ticket:v?.evidence?.ticket})}>{g('verify')}</button>
                  <button data-game-cancel disabled={s.busy} onclick={()=>s.act('cancel')}>{g('cancel')}</button>
                </div>
              </div>
            {:else}
              <div class="gn-wrap gn-buttons">
                <button class="gn-primary" data-game-hint disabled={s.busy} onclick={()=>s.act('hint',{depth:'nudge'})}><Icon name="sparkles"/>{g('hint')}</button>
                <button data-game-summary disabled={s.busy} onclick={()=>s.act('recap')}>{g('recap')}</button>
                <button data-game-next disabled={s.busy||!v.hint||v.hint.depth==='next'} onclick={()=>s.act('hint',{depth:'next'})}>{g('step')}<Icon name="chevron-right" size={13}/></button>
              </div>
            {/if}
          </div>
        {/if}
      </section>
      {/if}
      {#if v&&!s.choices&&!v.evidence?.ticket}
        <div class="gn-row gn-controls">
          <small><Icon name={art||v.seen?'eye':'eye-off'} size={15}/>{g(lesson?(art?'origin.practice':'notesOnly'):v.screen?'noWatch':'screenOff')}</small>
          {#if lesson}
            <button class="gn-text" data-game-switch onclick={choose}>{g('change')}</button>
            <button class="gn-text" data-game-visibility disabled={s.busy||!!s.leaving} onclick={()=>s.act(art?'clear':'practice')}>{g(art?'hide':'show')}</button>
          {:else if v.screen}
            {#if v.seen}<button class="gn-text" data-game-clear onclick={()=>s.act('clear')}>{g('revoke')}</button>{/if}
            <button class="gn-control" data-game-look disabled={s.busy||!!s.leaving} onclick={()=>s.act('windows')}><Icon name="scan-eye"/>{g('screen')}</button>
          {/if}
        </div>
      {/if}
    </div>
    {#if !v||picking}
      <GamePicker cancel={v?choose:undefined}/>
    {:else}
      {#key v.task}<Checkpoint/>{/key}
    {/if}
  </div>
</div>

<script lang="ts">
  import {g,cues} from './game';
  import {games as s} from './session.svelte';
  import Icon from '../Icon.svelte';
  let removing=$state(false);
  let cue=$derived(s.view?.seen??null);
  let label=$derived(s.view?.evidence?.ticket===null?s.view.evidence.probe.label:'');
  let withLabel=$derived([s.draft.text,label].filter(Boolean).join('\n'));
</script>

<section class="gn-panel gn-form" data-game-notes>
  <div class="gn-row">
    <h3><Icon name="notebook-pen" size={18}/>{g('edit')}</h3>
    {#if s.view?.saved}<button class="gn-text" onclick={()=>removing=true} data-game-delete disabled={s.busy}>{g('delete')}</button>{/if}
  </div>
  {#if removing}
    <div class="gn-warning" role="alert">
      {g('erase')}
      <div class="gn-wrap">
        <button disabled={s.busy} onclick={()=>removing=false}>{g('cancel')}</button>
        <button class="gn-danger" data-game-erase disabled={s.busy} onclick={()=>{void s.act('forget',{stamp:s.view?.saved?.stamp});removing=false}}>{g('delete')}</button>
      </div>
    </div>
  {/if}
  <fieldset disabled={s.busy||removing||!!s.leaving||!!s.choices||!!s.view?.evidence?.ticket}>
    <label>{g('goal')}
      <input data-game-goal maxlength="180" bind:value={s.draft.goal} placeholder={g(s.active?.key.practice?'goalExample':'goalGame')}/>
    </label>
    <div class="gn-note-field">
      <div class="gn-row">
        <label for="gn-text">{g('text')}</label>
        {#if label&&!s.draft.text.includes(label)&&withLabel.length<=960}
          <button class="gn-text" data-copy-label onclick={()=>s.draft.text=withLabel}>{g('copyLabel')}</button>
        {/if}
      </div>
      <textarea id="gn-text" data-game-text maxlength="960" rows="4" bind:value={s.draft.text} placeholder={g('placeholder')}></textarea>
    </div>
    <div class="gn-row">
      <label for="gn-cue">{g('landmark')}</label>
      {#if cue&&cue!==s.draft.cue}
        <button class="gn-text" data-copy-cue onclick={()=>s.draft.cue=cue}><Icon name="arrow-up" size={13}/>{g('copyCue')}</button>
      {/if}
    </div>
    <select id="gn-cue" bind:value={s.draft.cue} data-game-cue>
      <option value={null}>{g('none')}</option>
      {#each cues as c}<option value={c}>{g('cue.'+c)}</option>{/each}
    </select>
    <div class="gn-row">
      <small data-game-status class:gn-warm={s.dirty}><Icon name={s.dirty?'square-pen':'lock-keyhole'} size={14}/>
        {g(s.dirty?'unsaved':s.notice==='deleted'?'deleted':s.view?.saved?'kept':'local')}</small>
      <button data-game-save disabled={!s.hasNote||!s.dirty} class="gn-primary" onclick={()=>s.save()}>{g('save')}</button>
    </div>
  </fieldset>
</section>

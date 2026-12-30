<script lang="ts">
  import {onMount} from 'svelte';
  import Icon from '../Icon.svelte';
  import {clean,g,type Run,type Key,valid} from './game';
  import {games as s} from './session.svelte';
  let {cancel}:{cancel?:()=>void}=$props();
  let run=$state<Run>({key:{game:'',profile:'',slot:'',practice:false},scene:{chapter:1,place:''}});
  let known=$derived(s.keys.filter(k=>!k.practice));
  let selected=$state('');
  function load(key:Key){
    run.key={...key};run.scene.place='';
  }
  function fill(){
    if(selected===''){
      run.key={game:'',profile:'',slot:'',practice:false};run.scene.place='';
    }else if(known[Number(selected)])load(known[Number(selected)]);
  }
  function submit(event:SubmitEvent){
    event.preventDefault();
    if(valid(clean(run))&&!s.busy)void s.start(run);
  }
  onMount(()=>{
    if(s.active&&!s.active.key.practice){
      load(s.active.key);
      run.scene.chapter=s.active.scene.chapter;
    }
    void s.menu();
  });
  $effect(()=>{
    const key={...run.key};
    const chapter=run.scene.chapter;
    const timer=setTimeout(()=>void s.locations(key,chapter),180);
    return ()=>clearTimeout(timer);
  });
</script>

<form class="gn-panel gn-form" onsubmit={submit} data-game-form>
  <div class="gn-row">
    <h3><Icon name="gamepad-2" size={19}/>{g(known.length?'my':'new')}</h3>
    {#if cancel}<button type="button" class="gn-text" onclick={cancel}>{g('cancel')}</button>{/if}
  </div>
  {#if known.length}
    <select data-game-list aria-label={g('choose')} bind:value={selected} onchange={(e)=>{selected=e.currentTarget.value;fill()}}>
      <option value="">{g('newGame')}</option>
      {#each known as k,i}<option value={String(i)}>{k.game} · {k.profile} · {k.slot}</option>{/each}
    </select>
  {/if}
  <fieldset disabled={s.busy||!!s.leaving}>
    <label>{g('game')}<input data-game-name required maxlength="96" bind:value={run.key.game}/></label>
    <div class="gn-pair">
      <label>{g('profile')}<input data-game-profile required maxlength="64" bind:value={run.key.profile}/></label>
      <label>{g('slot')}<input data-game-slot required maxlength="48" bind:value={run.key.slot}/></label>
    </div>
    <div class="gn-pair gn-reverse">
      <label>{g('number')}<input data-game-chapter required min="1" max="9999" type="number" bind:value={run.scene.chapter}/></label>
      <label>{g('where')}<input data-game-place required list="gn-places" autocomplete="off" maxlength="96" bind:value={run.scene.place}/></label>
      <datalist id="gn-places">{#each s.places as p}<option value={p.place}></option>{/each}</datalist>
    </div>
    {#if s.places.length}
      <div class="gn-wrap">{#each s.places as p}<button type="button" class="gn-text" data-place-choice onclick={()=>run.scene.place=p.place}>{p.place}</button>{/each}</div>
    {/if}
    <button data-game-start class="gn-primary" disabled={!valid(clean(run))} type="submit">{g(selected?'resume':'start')}<Icon name="arrow-right"/></button>
  </fieldset>
  <small>{g('how')}</small>
</form>

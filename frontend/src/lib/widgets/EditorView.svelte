<script lang="ts">
  import {onMount,untrack} from 'svelte';
  import Sheet from './Sheet.svelte';
  import Icon from '../Icon.svelte';
  import { t } from '../i18n';
  import {desk} from './board.svelte';
  import {catalog,definition,profileNames,sizes,type WidgetKey,type Profile} from './catalog';
  import {example,baseDesign,amend,fieldsFor,formats,hasMetric,changed,label,buttons,reactions,triggers,
    selectActive,trialLines,type Design,type Rule,type Entry,type Field,type Edit,type Trial} from './editor';
  import {personal,testDesign,dictate} from './editor.svelte';

  let {start}:{start:{key:WidgetKey;shown:Field[];trial:boolean}}=$props();
  type Version={design:Design;id:number|null;profile:Profile};
  let base=$state.raw<Version>({design:baseDesign('region',t('pw.export')),profile:untrack(()=>desk.current),id:null});
  let current=$state.raw<Version>(untrack(()=>base));
  let undo=$state.raw<Version[]>([]);
  let loading=$state(true),pending=$state(false),confirm=$state(false),mic=$state(false),scope=$state(0);
  let phrase=$state(''),error=$state(''),notice=$state('');
  let results=$state.raw<Trial|null>(null);
  let conflict=$state.raw<string[]>([]);
  let dead=false;
  const token=Math.floor(Math.random()*2**32)+1;
  const d=$derived(current.design),r=$derived(d.rule),profile=$derived(current.profile),id=$derived(current.id);
  const entries=$derived(personal.book?.library.entries??[]);
  const displays=$derived(personal.book?.displays??[]);
  const before=$derived(changed(base.design,d));
  const differences=$derived([...before,...(profile!==base.profile?['profile']:[]),...(id!==base.id?['copy']:[])]);
  const sample=$derived(example(d));
  const trial=$derived(results?.preview??null);
  const numbers=$derived(fieldsFor(d.source).filter(hasMetric));
  const gauges=$derived(d.fields.some(hasMetric));
  const available=$derived(displays.some((_,i)=>i+1===d.display));
  const changedElsewhere=$derived(!loading&&personal.book?.library.revision!==scope);
  function close(){personal.start=null;}
  function resetAlerts(){confirm=false;error=notice='';results=null;}
  function remember(v:Version){
    resetAlerts();
    undo=[...undo.slice(-24),current];current=v;
  }
  function update(patch:Edit){
    let next=amend(d,patch);
    if(!next.fields.length){error='choose';return;}
    if(next.format==='gauge'&&!next.fields.some(hasMetric))next={...next,format:'card'};
    remember({...current,design:next});
  }
  function rule(patch:Partial<Rule>){if(r)update({rule:{...r,...patch}});}
  function chosen(source:WidgetKey,entry?:Entry){
    const design=entry?.design??baseDesign(source,source==='region'?t('pw.export'):t(definition(source).name));
    resetAlerts();conflict=[];undo=[];phrase='';
    base=current={design,id:entry?.id??null,profile:entry?.profile??desk.current};
    scope=personal.book?.library.revision??0;
  }
  function copy(target:Profile=current.profile){
    remember({design:{...d,name:d.name.slice(0,36).trim()+' '+t('pw.copySuffix')},id:null,profile:target});
  }
  function choose(id:number){
    const e=entries.find(e=>e.id===id);
    chosen(e?.design.source??d.source,e);
  }
  function accept(response:Trial){
    const next=response.draft;
    if(next.copy)copy(next.copy);
    else if(changed(d,next.design).length)remember({...current,design:next.design});
    results=response;
    if(!next.changed.length&&!response.preview)notice='checked';
  }
  function reason(e:unknown){
    const s=String(e);
    return ['invalid','unknown','missing','conflict','blocked','limit','storage'].includes(s)?s:'failed';
  }
  async function test(request:object){
    if(pending||mic)return;
    resetAlerts();pending=true;
    try{
      const value=await testDesign({base:d,...request});
      if(!dead)accept(value);
    }catch(e){error=reason(e);}
    finally{pending=false;}
  }
  async function listen(){
    if(mic){await dictate(token,'finish').catch(()=>{});return;}
    if(pending)return;
    resetAlerts();mic=true;
    try{
      const patch=await dictate(token,'start');
      mic=false;
      if(!dead&&patch)await test({action:'update',patch});
    }catch{error='noVoice';}
    finally{mic=false;}
  }
  async function compare(){
    const now=await personal.read();
    const latest=now?.library.entries.find(e=>e.id===id);
    conflict=latest?[...changed(base.design,latest.design),...(base.profile===latest.profile?[]:['profile'])]:[];
    error='conflict';
  }
  async function save(action:'save'|'remove'|'toggle'){
    if(pending||mic)return;
    if(action==='remove'&&!confirm){confirm=true;return;}
    if(action!=='save'&&!id)return;
    resetAlerts();pending=true;
    try{
      if(changedElsewhere){await compare();return;}
      const previous=entries.find(e=>e.id===id);
      const next=await personal.change(scope,action==='save'?{action,id,profile,design:{...d,name:d.name.trim()}}:{action,id:id!});
      if(dead)return;
      const item=next.library.entries.find(e=>e.id===(next.saved??id));
      if(previous?.active&&(!item||previous.profile!==item.profile))desk.install({...previous,active:false},next.displays);
      if(item)desk.install(item,next.displays);
      if(item?.design.pinned&&item.active&&!next.displays[item.design.display-1]){
        chosen(item.design.source,item);
        notice='waitScreen';
      }else close();
    }catch(e){
      if(reason(e)==='conflict')await compare();
      else error=reason(e);
    }finally{pending=false;}
  }
  onMount(()=>{
    void (async()=>{
      const b=await personal.read();
      if(dead)return;
      loading=false;
      if(!b){error='failed';return;}
      chosen(start.key,selectActive(b.library.entries,desk.current,start.key));
      if(start.shown.length)await test({action:'shown',fields:start.shown});
      else if(start.trial)await test({action:'trial'});
    })();
    return ()=>{dead=true;if(mic)void dictate(token,'cancel').catch(()=>{});};
  });
</script>

<Sheet wide title={t('pw.open')} onclose={close}>
  <div class="layout" data-editor>
    {#if loading}
      <p>{t('field.wait')}</p>
    {:else if !personal.book}
      <p role="alert">{t('pw.failed')}</p>
    {:else}
      <fieldset class="shelf" disabled={pending||mic}>
        <label>
          {t('pw.variant')}
          <select data-variant value={id??0} onchange={e=>choose(Number(e.currentTarget.value))}>
            <option value={0}>{t('pw.new')}</option>
            {#each entries as e (e.id)}
              <option value={e.id}>{e.active?'✓ ':''}{e.design.name} · {t(`board.${e.profile}`)}</option>
            {/each}
          </select>
        </label>
        {#if id}
          <button data-copy onclick={()=>copy()}><Icon name="copy" size={14}/>{t('pw.copy')}</button>
          <button data-toggle onclick={()=>save('toggle')}>{t(entries.find(e=>e.id===id)?.active?'pw.disable':'pw.enable')}</button>
          <button data-delete class:danger={confirm} onclick={()=>save('remove')} aria-label={t('pw.remove')}>
            <Icon name="trash" size={14}/>{confirm?t('pw.sure'):''}
          </button>
        {/if}
      </fieldset>
      <div class="prompt">
        <input data-start data-phrase type="text" bind:value={phrase} disabled={pending||mic} maxlength="450"
          placeholder={t(mic?'pw.speaking':'pw.phrase')} aria-label={t('pw.phrase')}
          onkeydown={e=>{if(e.key==='Enter'&&phrase.trim())void test({action:'phrase',text:phrase})}}/>
        <button data-dictate class:listening={mic} onclick={listen} disabled={pending} aria-label={t('pw.dictate')} title={t('pw.dictate')}>
          <Icon name={mic?'stop':'mic'} size={16}/>
        </button>
        <button data-apply disabled={pending||mic||!phrase.trim()} onclick={()=>test({action:'phrase',text:phrase})} aria-label={t('pw.apply')}><Icon name="arrow-right" size={17}/></button>
      </div>
      <div class="columns">
        <fieldset disabled={pending||mic}>
          <div class="pair">
            <label>{t('pw.origin')}
              <select data-source disabled={!!id} value={d.source}
                onchange={e=>chosen(e.currentTarget.value as WidgetKey)}>
                {#each catalog as w}<option value={w.key}>{t(w.name)}</option>{/each}
              </select>
            </label>
            <label>{t('pw.profile')}
              <select data-pw-profile value={profile} onchange={e=>remember({...current,profile:e.currentTarget.value as Profile})}>
                {#each profileNames as p}<option value={p}>{t(`board.${p}`)}</option>{/each}
              </select>
            </label>
          </div>
          <label>{t('pw.name')}
            <input data-name value={d.name} maxlength="48" oninput={e=>update({name:e.currentTarget.value})}/>
          </label>
          <div class="line">
            <span>{t('pw.fields')}</span>
            {#each fieldsFor(d.source) as key}
              <button data-check-field={key} aria-pressed={d.fields.includes(key)}
                onclick={()=>update(d.fields.includes(key)?{remove:[key]}:{add:[key]})}>
                {#if d.fields.includes(key)}<Icon name="check" size={12}/>{/if}{label(key)}
              </button>
            {/each}
          </div>
          <div class="pair">
            <label>{t('pw.format')}
              <select data-format value={d.format} onchange={e=>update({format:e.currentTarget.value as Design['format']})}>
                {#each formats as f}<option value={f} disabled={f==='gauge'&&!gauges}>{label(f)}</option>{/each}
              </select>
            </label>
            <label>{t('pw.size')}
              <select data-pw-size value={d.size} onchange={e=>update({size:e.currentTarget.value as Design['size']})}>
                {#each sizes as size}<option>{size}</option>{/each}
              </select>
            </label>
          </div>
          <div class="pair">
            <label class="check"><input type="checkbox" data-pw-pin checked={d.pinned} onchange={()=>update({pinned:!d.pinned})}/>{t('pw.pinned')}</label>
            <label>{t('pw.display')}
              <select data-display disabled={!d.pinned} value={d.display} onchange={e=>update({display:Number(e.currentTarget.value)})}>
                {#each displays as screen,i}<option value={i+1}>{i+1} · {screen.width}×{screen.height}</option>{/each}
                {#if !available}<option value={d.display}>{d.display} · {t('pw.absent')}</option>{/if}
              </select>
            </label>
          </div>
          {#if !available&&d.pinned}<p>{t('pw.waitScreen')}</p>{/if}
          <label>{t('pw.button')}
            <select data-button value={d.button} onchange={e=>update({button:e.currentTarget.value as Design['button']})}>
              {#each buttons as b}<option value={b} disabled={b==='trial'&&!r}>{label('do.'+b)}</option>{/each}
            </select>
          </label>
          {#if r&&d.source!=='load'}
            <label class="check"><input type="checkbox" data-collapse checked={d.collapse} onchange={()=>update({collapse:!d.collapse})}/>{t('pw.collapse')}</label>
          {/if}
        </fieldset>

        <fieldset disabled={pending||mic} class="right">
          <div class="sample" data-sample={d.format}>
            <div class="sample-title"><Icon name={definition(d.source).icon} size={15}/><b>{d.name}</b><small>{t('pw.preview')}</small></div>
            <strong>{sample.headline}</strong>
            {#if sample.progress!==undefined&&d.format!=='line'}<progress class:ring={d.format==='gauge'} value={sample.progress} max="100"></progress>{/if}
            {#each sample.lines??[] as line}<span>{line}</span>{/each}
            {#if d.button!=='none'}<span class="link">{label('do.'+d.button)} <Icon name="arrow-right" size={13}/></span>{/if}
          </div>
          {#if r}
            <label class="check"><input data-rule type="checkbox" checked={r.enabled} onchange={()=>rule({enabled:!r?.enabled})}/>{t('pw.rule')}</label>
            <div class="pair">
              <label>{t('pw.when')}
                <select data-when value={r.when} onchange={e=>{
                  const when=e.currentTarget.value as Rule['when'];
                  rule({when,hold:when==='missing'?30:when==='above'&&d.source==='load'?120:0});
                }}>
                  {#each triggers as w}
                    {#if d.source!=='load'||w==='above'||w==='missing'}<option value={w}>{label('when.'+w)}</option>{/if}
                  {/each}
                </select>
              </label>
              <label>{t('pw.reaction')}
                <select data-reaction value={r.reaction} onchange={e=>rule({reaction:e.currentTarget.value as Rule['reaction']})}>
                  {#each reactions as mode}<option value={mode}>{label('then.'+mode)}</option>{/each}
                </select>
              </label>
            </div>
            {#if r.when==='above'}
              {@const unit=r.metric==='time'?t('pw.seconds'):r.metric==='number'?'':'%'}
              <div class="trio">
                <label>{t('pw.metric')}
                  <select data-metric value={r.metric} onchange={e=>rule({metric:e.currentTarget.value as Field})}>
                    {#each numbers as f}<option value={f}>{label(f)}</option>{/each}
                  </select>
                </label>
                <label>{t('pw.above')} {unit}<input data-limit type="number" value={r.above} min="2" onchange={e=>rule({above:e.currentTarget.valueAsNumber})}/></label>
                <label>{t('pw.reset')} {unit}<input data-reset type="number" value={r.reset} min="1" onchange={e=>rule({reset:e.currentTarget.valueAsNumber})}/></label>
              </div>
            {/if}
            <div class="pair">
              <label>{t('pw.hold')}<input type="number" min={r.when==='missing'?1:0} max="86400" data-hold value={r.hold} onchange={e=>rule({hold:e.currentTarget.valueAsNumber})}/></label>
              <button data-trial onclick={()=>test({action:'trial'})}><Icon name="play" size={14}/>{t('pw.do.trial')}</button>
            </div>
            {#if trial}
              <div data-result class="results" role="status">
                {#each trialLines(r.when,trial) as row}
                  <div><span>{label('trace.'+row.key)}</span><b>{row.n}</b></div>
                {/each}
                <p>{t('pw.dry')}</p>
              </div>
            {:else}
              {#if d.source==='region'&&r.enabled&&r.when!=='missing'}
                <p>{t('pw.needs')} {label(r.when==='above'?r.metric:'stage')}{r.when==='ready'?' · '+t('pw.pickFile'):''}</p>
              {/if}
            {/if}
          {:else}
            <p>{t('pw.themeOnly')}</p>
          {/if}
          <p>{t(profile==='call'?'pw.callHelp':'pw.safe')}</p>
        </fieldset>
      </div>
      {#if error||notice||changedElsewhere}
        <div role="status" class="feedback" class:warn={error||changedElsewhere} data-feedback>
          {label(error||(changedElsewhere?'conflict':notice))}
          {#if changedElsewhere}
            {conflict.map(label).join(', ')}
            <button data-compare onclick={compare}>{t('pw.compare')}</button>
            <button onclick={()=>choose(id??0)}>{t('pw.reload')}</button>
            <button onclick={()=>{scope=personal.book?.library.revision??scope;copy();}}>{t('pw.copy')}</button>
          {/if}
        </div>
      {/if}
      <footer>
        <p data-diff>{t('pw.version',{n:scope})} · {differences.map(label).join(' · ')||t('pw.clean')}</p>
        <button disabled={pending||mic||!undo.length} onclick={()=>{current=undo.at(-1)!;undo=undo.slice(0,-1);resetAlerts();}} data-undo aria-label={t('pw.undo')}><Icon name="rotate-ccw" size={15}/></button>
        <button disabled={!d.name.trim()||pending||mic||changedElsewhere} data-save class="primary" onclick={()=>save('save')}><Icon name="check" size={15}/>{t('pw.save')}</button>
      </footer>
    {/if}
  </div>
</Sheet>

<style>
  .layout{display:grid;gap:13px;font-size:13px}
  .columns,.pair,.trio{display:grid;gap:12px;grid-template-columns:repeat(2,minmax(0,1fr));align-items:end}
  .columns{align-items:start;gap:22px}
  .trio{grid-template-columns:1.3fr 1fr 1fr;gap:8px}
  fieldset,label{display:grid;gap:11px;min-width:0;margin:0;padding:0;border:none}
  label,.line>span{gap:6px;color:var(--ink2);font-size:12px;font-weight:620}
  .line>span{width:100%}
  p{margin:0;color:var(--sub);font-size:12px;line-height:1.5;overflow-wrap:anywhere}
  .shelf,.prompt,.line,button,footer,.check,.sample-title,.feedback{display:flex;align-items:center;gap:8px;min-width:0}
  .check{min-height:36px;cursor:pointer;font-size:13px;color:var(--ink)}
  .shelf{align-items:end;flex-wrap:wrap}
  .line,.feedback,footer{flex-wrap:wrap}
  .shelf label,.prompt input,footer p{flex:1;min-width:148px}
  .prompt input{min-width:0}
  .prompt{background:var(--surface);padding:5px 6px 5px 12px;border-radius:13px;border:1px solid var(--line2);gap:4px}
  .prompt:focus-within{border-color:var(--accent)}
  select,input,button{font:inherit;color:var(--ink);accent-color:var(--accent)}
  input:not([type=checkbox]),button,select{background:#ffffff08;border:1px solid var(--line2);border-radius:10px;min-height:36px;
    width:100%;min-width:0;font-size:13px;box-sizing:border-box;padding:7px 10px}
  .prompt input:not([type=checkbox]){background:transparent;border:0;outline:0;padding:5px 2px;font-weight:500}
  option{background:var(--panel)}
  input[type=checkbox]{width:15px;height:15px;margin:0}
  button{width:auto;font-weight:620;cursor:pointer;justify-content:center;font-size:12px}
  button:disabled,select:disabled{opacity:.46;cursor:default}
  button:not(:disabled):hover{background:var(--line2);border-color:var(--accent)}
  .line{gap:6px}
  .line button{min-height:29px;border-radius:22px;padding:5px 10px;gap:5px}
  button[aria-pressed=true],.prompt button{background:rgba(var(--v-rgb),.16);border-color:rgba(var(--v-rgb),.25);color:var(--ink-v)}
  .prompt button{border:0}
  .sample{background:radial-gradient(95% 125% at top right,#9271ed26,transparent),var(--panel);
    border:1px solid var(--line2);display:grid;gap:8px;border-radius:17px;padding:16px;overflow-wrap:anywhere}
  .sample-title{color:var(--ink-v);margin-bottom:4px}
  .sample-title small{margin-left:auto;color:var(--sub);font-weight:550}
  .sample strong{font-size:22px;line-height:1.24;letter-spacing:-.4px}
  .sample[data-sample=line] strong{font-size:16px}
  .sample>span{color:var(--ink2);font-size:12px}
  .sample>span.link{display:flex;align-items:center;gap:4px;color:var(--ink-v);font-weight:650}
  progress{appearance:none;height:5px;width:100%;border:0;overflow:hidden;border-radius:8px}
  progress::-webkit-progress-bar{background:var(--line2)}
  progress::-webkit-progress-value{background:linear-gradient(90deg,#9f88ee,#ceb8ff);border-radius:8px}
  progress.ring{height:9px}
  .results{display:grid;gap:6px;padding:12px;background:var(--panel);border-radius:12px;font-size:12px}
  .results div{display:flex;justify-content:space-between;gap:12px}
  .results b{color:var(--ok)}
  .feedback{padding:10px;background:var(--line);border-radius:10px}
  .feedback.warn,.danger,.prompt .listening{color:var(--bad-hi)}
  footer{position:sticky;bottom:-22px;z-index:1;background:var(--fill);padding-bottom:12px;border-top:1px solid var(--line2);padding-top:12px}
  .primary{color:var(--ink-v);background:rgba(var(--v-rgb),.22);border-color:rgba(var(--v-rgb),.28)}
  @media(max-width:720px){.columns{grid-template-columns:minmax(0,1fr);gap:14px}.pair{gap:8px}.trio{grid-template-columns:1fr 1fr}.trio label:first-child{grid-column:1/-1}}
</style>

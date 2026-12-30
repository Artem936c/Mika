<script lang="ts">
  import { onDestroy } from 'svelte';
  import { t } from '../i18n';
  import { lang } from '../locale.svelte';
  import Icon from '../Icon.svelte';
  import { readSketch, type Brief, type Sketch } from './sketch';

  let { pending, submit, cancel }: {
    pending:boolean; submit:(brief:Brief)=>void; cancel:()=>void;
  } = $props();
  let request = $state('');
  let title = $state('');
  let filter = $state<'auto'|'on'|'off'>('auto');
  let image = $state.raw<Sketch|null>(null);
  let file = $state<HTMLInputElement>();
  let reading = $state(false);
  let problem = $state(false);
  let revision=0;
  const disabled=$derived(pending || reading || problem || (!image && !request.trim()));

  function clear() {
    ++revision;
    if (file) file.value='';
    reading=false;
    image=null;
    problem=false;
  }
  async function inspect() {
    const input=file?.files?.[0];
    if (!input) {clear(); return;}
    const now=++revision;
    reading=true;
    problem=false;
    image=null;
    try {
      const sketch=await readSketch(input);
      if (now===revision) image=sketch;
    } catch {
      if (now===revision) problem=true;
    } finally {
      if (now===revision) reading=false;
    }
  }
  function create(e:SubmitEvent) {
    e.preventDefault();
    if(disabled) return;
    submit({ request, title, locale:lang(), sketch:image, filter:filter==='auto'?null:filter==='on' });
  }
  onDestroy(()=>{++revision;});
</script>

<form class="brief" onsubmit={create} data-code-brief>
  <header>
    <div class="glyph"><Icon name="pencil" size={19}/></div>
    <div>
      <h4>{t('draft.create')}</h4>
      <p>{t('draft.intro')}</p>
    </div>
  </header>
  <div class="fields">
    <label>{t('draft.title')}
      <input type="text" bind:value={title} maxlength="80" placeholder={t('draft.default')} disabled={pending}/>
    </label>
    <label>{t('draft.filter')}
      <select bind:value={filter} disabled={pending}>
        <option value="auto">{t('draft.auto')}</option>
        <option value="on">{t('draft.on')}</option>
        <option value="off">{t('draft.off')}</option>
      </select>
    </label>
  </div>
  <label>{t('draft.description')}
    <textarea rows="2" bind:value={request} maxlength="900" placeholder={t('draft.example')} disabled={pending}></textarea>
  </label>
  <div class="upload">
    <div class="picture"><Icon name="image" size={21}/></div>
    <div class="file">
      <label class="pick">{t('draft.sketch')}
        <input bind:this={file} type="file" accept="image/png,image/jpeg" disabled={pending || reading} onchange={inspect} />
      </label>
      {#if image}
        <p role="status">{image.width} × {image.height} · {t(image.columns===1?'draft.rows':'draft.cards')} · {t(image.dark?'draft.dark':'draft.light')}</p>
      {:else if reading}
        <p role="status">{t('draft.reading')}</p>
      {:else if problem}
        <p role="alert" class="error">{t('draft.invalid')}</p>
      {:else}
        <p>{t('draft.privacy')}</p>
      {/if}
    </div>
    {#if image || problem}
      <button type="button" class="bt reset" disabled={pending} aria-label={t('draft.remove')} onclick={clear}><Icon name="x"/></button>
    {/if}
  </div>
  <footer>
    <button type="button" class="bt" onclick={cancel}><Icon name={pending?'stop':'back'}/>{t(pending?'project.stop':'draft.back')}</button>
    <button type="submit" class="bt pri" disabled={disabled}><Icon name="plus"/>{t('draft.submit')}</button>
  </footer>
</form>

<style>
  .brief, label { display:grid; gap:6px; min-width:0 }
  .brief { padding:13px 15px; gap:9px; border-radius:17px; background:rgba(var(--v-rgb),.04); border:1px solid rgba(var(--v-rgb),.24) }
  header, footer, .upload { display:flex; align-items:center; gap:12px; min-width:0 }
  h4,p { margin:0 }
  h4 { font-size:16px; font-weight:650 }
  p { color:var(--ink2); line-height:1.5; font-size:12px; margin-top:3px; overflow-wrap:anywhere }
  .glyph,.picture { display:grid; place-items:center; width:36px; height:36px; flex:none; color:var(--ink-v); background:rgba(var(--v-rgb),.14); border-radius:10px }
  .fields { display:grid; grid-template-columns:minmax(0,1fr) minmax(142px,35%); gap:11px }
  label { font-size:12px; color:var(--ink2) }
  input,select,textarea { box-sizing:border-box; font:inherit; font-size:13px; min-width:0; width:100%; color:var(--ink); border-radius:9px; background:var(--island); border:1px solid var(--line2); padding:7px 8px }
  textarea { resize:vertical; min-height:54px; max-height:140px; line-height:1.5 }
  input:focus-visible,select:focus-visible,textarea:focus-visible { outline:2px solid var(--v); outline-offset:2px }
  input::placeholder, textarea::placeholder { color:var(--mute) }
  .upload { padding:7px; border-radius:11px; border:1px dashed var(--line2) }
  .picture { background:transparent; width:24px }
  .file { min-width:0; flex:1 }
  .pick { position:relative; display:inline-flex; align-items:center; min-height:25px; padding:1px 9px;
    border-radius:7px; background:rgba(var(--v-rgb),.11); border:1px solid var(--line2); color:var(--ink); cursor:pointer }
  .pick:focus-within { outline:2px solid var(--v); outline-offset:2px }
  .pick input { position:absolute; inset:0; width:100%; height:100%; opacity:0; padding:0; cursor:pointer }
  .error { color:var(--bad) }
  .bt { font-size:12px; padding:8px 11px }
  .reset { padding:6px }
  footer { justify-content:space-between; flex-wrap:wrap; gap:7px }
  @container (width<440px) {
    .brief {padding:12px}
    .fields {grid-template-columns:1fr}
    .picture {display:none}
  }
</style>

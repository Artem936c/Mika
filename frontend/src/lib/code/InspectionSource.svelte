<script lang="ts">
  import {onMount,untrack} from 'svelte';
  import {t} from '../i18n';
  import type {Phase} from './evidence';
  import type {SourceView} from './inspection';

  let {file,line,phase,back}:{
    file:SourceView;line:number|null;phase:Phase;back:()=>void
  }=$props();
  const lines=$derived(file.text.split(/\r\n?|\n/));
  const count=48;
  let first=$state(untrack(()=>Math.max(0,(line??1)-4)));
  let code:HTMLDivElement;
  const page=$derived(lines.slice(first,first+count));
  function scroll(offset:number){
    first=Math.max(0,Math.min(lines.length-1,first+offset));
    code.scrollTop=0;
    code.scrollLeft=0;
  }
  onMount(()=>{code.scrollTop=0;});
</script>

<div data-inspect-file>
  <div class="title">
    <button class="bt" onclick={back} data-inspect-back>← {t('parser.back')}</button>
    <small>{t(`parser.${phase}`)} · {file.sha256.slice(0,12)}</small>
  </div>
  <bdi>{file.path}</bdi>
  <div class="code" bind:this={code}>
    {#each page as text,i}
      {@const n=first+i+1}
      <div class:hot={n===line} data-inspect-line={n}><span>{n}</span><code>{text || ' '}</code></div>
    {/each}
  </div>
  <div class="title">
    <button class="bt" disabled={!first} onclick={()=>scroll(-count)}>{t('parser.prev')}</button>
    <small>{first+1}–{first+page.length} / {lines.length}</small>
    <button class="bt" disabled={first+count>=lines.length} onclick={()=>scroll(count)}>{t('parser.next')}</button>
  </div>
</div>

<style>
  .title { display:flex; align-items:center; flex-wrap:wrap; gap:8px; justify-content:space-between; }
  small { color:var(--mute); }
  bdi { display:block; color:var(--ink); margin:6px 0; }
  button { font-size:12px; padding:6px 8px; }
  .code { overflow:auto; max-height:clamp(144px,calc(100cqh - 360px),470px); margin:6px 0; background:rgba(0,0,0,.18); border-radius:8px; scrollbar-width:thin; }
  .code div { display:flex; width:max-content; min-width:100%; font:12px/1.6 'Cascadia Code',Consolas,monospace; color:var(--ink2); }
  .code span { flex:none; width:52px; padding:0 8px 0 2px; text-align:right; font-size:11px; color:var(--mute); }
  .code code { white-space:pre; padding-right:12px; tab-size:4; user-select:text; font:inherit; }
  .code .hot { color:var(--ink); background:rgba(250,194,91,.14); }
  .hot span { color:var(--warn); }
</style>

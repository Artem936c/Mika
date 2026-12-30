<script lang="ts">
  import { onMount,type Snippet } from 'svelte';
  import { t } from '../i18n';
  import Icon from '../Icon.svelte';

  let {title,onclose,children,wide=false}:{title:string;onclose:()=>void;children:Snippet;wide?:boolean}=$props();
  let sheet:HTMLDialogElement;
  onMount(()=>{
    sheet.showModal();
    (sheet.querySelector('[data-start]') as HTMLElement|null)?.focus();
    return ()=>sheet.close();
  });
</script>
<dialog data-workspace-sheet bind:this={sheet} aria-label={title} class:wide oncancel={(e)=>{e.preventDefault();onclose()}}
  onpointerdown={e=>{if(e.target===sheet) {
    const r=sheet.getBoundingClientRect();
    if(e.clientX<r.left||e.clientX>r.right||e.clientY<r.top||e.clientY>r.bottom) onclose();
  }}}>
  <header><strong>{title}</strong><button title={t('board.close')} aria-label={t('board.close')} onclick={onclose}><Icon name="x"/></button></header>
  <div class="inner">{@render children()}</div>
</dialog>

<style>
  dialog{--fill:color-mix(in srgb,var(--raised) 95%,var(--ink));border:1px solid var(--line2);background:var(--fill);color:var(--ink);
    max-height:calc(100dvh - 48px);max-width:calc(100dvw - 40px);width:450px;box-shadow:0 28px 120px #0504138c;
    border-radius:21px;margin:auto;padding:0;overflow:hidden}
  dialog[open]{display:flex;flex-direction:column}
  dialog::backdrop{background:#0605109e;backdrop-filter:blur(4px)}
  .wide{width:812px}
  header{display:flex;align-items:center;justify-content:space-between;gap:16px;padding:18px 22px 12px}
  strong{font-size:18px;line-height:1.4;letter-spacing:-.035em}
  button{display:grid;place-items:center;width:30px;height:30px;cursor:pointer;border-radius:10px;background:none;border:0;color:var(--ink2)}
  button:hover{background:var(--line2);color:var(--ink)}
  .inner{padding:6px 22px 22px;overflow:auto}
</style>

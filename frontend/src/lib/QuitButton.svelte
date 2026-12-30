<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import Icon from './Icon.svelte';
  import { t } from './i18n';

  let closing = $state(false);
  let failed = $state(false);

  async function quit(event: MouseEvent) {
    event.stopPropagation();
    if (closing) return;
    failed = false;
    closing = true;
    try {
      // Use the same native close request as Alt+F4.
      await getCurrentWindow().close();
    } catch {
      failed = true;
      closing = false;
    }
  }
</script>

<button class="quit" data-quit-mika title={t('home.quitHint')} aria-label={t('home.quit')}
  aria-keyshortcuts="Alt+F4" disabled={closing} onclick={quit}>
  <Icon name="x" size={18}/>
</button>
{#if failed}
  <div class="quit-error" role="alert">{t('home.quitError')}</div>
{/if}

<style>
  .quit {
    display: inline-grid;
    place-items: center;
    width: 34px;
    height: 34px;
    padding: 0;
    flex: none;
    border: 0;
    border-radius: 9px;
    color: var(--ink2);
    background: transparent;
    cursor: pointer;
    transition: background .12s, color .12s;
  }
  .quit:hover, .quit:focus-visible { color: white; background: #c42b3c; }
  .quit:active { background: #a32233; }
  .quit:disabled { opacity: .65; cursor: progress; }
  .quit-error {
    position: absolute;
    top: 48px;
    right: 12px;
    max-width: min(300px, 75%);
    z-index: 30;
    color: var(--ink);
    background: var(--raised);
    padding: 10px 14px;
    border: 1px solid var(--bad);
    border-radius: 10px;
    font-size: 13px;
    font-weight: 500;
    line-height: 1.45;
    white-space: normal;
  }
</style>

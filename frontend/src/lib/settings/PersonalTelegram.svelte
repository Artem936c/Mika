<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { onMount } from 'svelte';
  import { t } from '../i18n';
  import { canLink, qrData, telegramPhase, type PersonalView } from '../personalTelegram';

  let viewState = $state<PersonalView | null>(null);
  let phase = $derived(telegramPhase(viewState?.phase));
  let image = $derived(phase === 'qr' ? qrData(viewState?.qr) : null);
  let expanded = $state(false);
  let apiId = $state('');
  let apiHash = $state('');
  let password = $state('');
  let remember = $state(false);
  let waiting = $state(false);
  let cancelled = false;
  let revision = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function failure(reason: string | null) {
    switch (reason) {
      case 'library': return t('personal.library');
      case 'storage': return t('personal.storage');
      case 'credentials': return t('personal.credentials');
      case 'timeout': return t('personal.timeout');
      case 'password': return t('personal.password');
      default: return t('personal.error');
    }
  }

  function clearInput() {
    apiId = apiHash = password = '';
    remember = false;
  }

  async function update(command = 'status', args: Record<string, unknown> = {}) {
    clearTimeout(timer);
    const seq = ++revision;
    waiting = command !== 'status';
    try {
      let view: PersonalView;
      if (command === 'password') {
        const accepted = await invoke<boolean>('personal_telegram_password', args);
        if (!accepted) throw new Error();
        view = { phase: 'checking', reason: null, qr: null, remembered: false, account: null };
      } else {
        view = await invoke<PersonalView>('personal_telegram_' + command, args);
      }
      if (cancelled || revision !== seq) return;
      viewState = view;
      if (command !== 'status' || view.phase !== 'password') password = '';
      if (['starting', 'closing', 'identifying', 'qr', 'checking', 'password', 'ready'].includes(view.phase)) {
        timer = setTimeout(() => void update(), view.phase === 'ready' ? 5000 : 950);
      }
    } catch {
      if (cancelled || revision !== seq) return;
      viewState = { phase: 'error', reason: null, qr: null, remembered: false, account: null };
    } finally {
      if (seq === revision) waiting = false;
    }
  }

  function link() {
    if (waiting || !canLink(apiId, apiHash, !!viewState?.remembered)) return;
    void update('connect', { apiId: Number(apiId), apiHash, remember: remember || !apiId });
    clearInput();
  }

  function unlock() {
    if (waiting || !password) return;
    void update('password', { password });
    password = '';
  }

  function disconnect() {
    clearInput();
    void update('disconnect');
  }

  onMount(() => {
    void update();
    return () => {
      cancelled = true;
      clearTimeout(timer);
      clearInput();
    };
  });
</script>

<section class="personal-telegram" aria-label={t('personal.header')}>
  <button class="heading" aria-expanded={expanded} onclick={() => { expanded = !expanded; if (!expanded) clearInput(); }}>
    <span><b>{t('personal.header')}</b><small>{t('personal.summary')}</small></span>
    <span class="signal" class:connected={phase === 'ready'}>{phase === 'ready' ? (viewState?.account ?? 'Telegram') : (expanded ? '−' : '+')}</span>
  </button>
  {#if expanded}
    <div class="details">
      {#if !viewState}
        <p role="status">{t('personal.progress')}</p>
      {:else if phase === 'missing'}
        <p>{t('personal.missing')}</p>
      {:else if phase === 'idle' || phase === 'error'}
        {#if phase === 'error'}<p class="trouble" role="alert">{failure(viewState.reason)}</p>{/if}
        <p>{t('personal.local')}</p>
        <p>{t('personal.scope')}</p>
        {#if !viewState.remembered}
          <p>{t('personal.ask')}</p>
          <div class="keys">
            <label>API ID<input class="fld" inputmode="numeric" autocomplete="off" maxlength="10" bind:value={apiId} /></label>
            <label>API hash<input class="fld" type="password" autocomplete="off" maxlength="32" bind:value={apiHash} /></label>
          </div>
          <label class="remember"><input type="checkbox" bind:checked={remember} />{t('personal.save')}</label>
        {/if}
        <div class="actions">
          <button class="bt pri" disabled={waiting || !canLink(apiId, apiHash, viewState.remembered)} onclick={link}>
            {viewState.remembered ? t('personal.restore') : t('personal.link')}
          </button>
          {#if viewState.remembered}<button class="bt" disabled={waiting} onclick={disconnect}>{t('personal.forget')}</button>{/if}
        </div>
      {:else if phase === 'ready'}
        <p class="account" role="status">{viewState.account ? t('personal.ready', { account: viewState.account }) : t('personal.unbound')}</p>
        <p>{t('personal.scope')}</p>
        <button class="bt" disabled={waiting} onclick={disconnect}>{t('personal.disconnect')}</button>
      {:else if phase === 'closing'}
        <p role="status">{t('personal.closing')}</p>
      {:else}
        {#if phase === 'qr' && image}
          <div class="scan">
            <img src={image} alt={t('personal.qrAlt')} draggable="false" />
            <p>{t('personal.qr')}</p>
          </div>
        {:else if phase === 'password'}
          {#if viewState.reason}<p class="trouble" role="alert">{failure(viewState.reason)}</p>{/if}
          <label>{t('personal.secret')}
            <input class="fld" type="password" autocomplete="off" maxlength="512" bind:value={password}
              onkeydown={(e) => { if (e.key === 'Enter') { e.preventDefault(); unlock(); } }} />
          </label>
          <button class="bt pri" disabled={waiting || !password} onclick={unlock}>{t('personal.enter')}</button>
        {:else}
          <p role="status">{t('personal.progress')}</p>
        {/if}
        <button class="bt" disabled={waiting} onclick={disconnect}>{t('personal.stop')}</button>
      {/if}
    </div>
  {/if}
</section>

<style>
  .personal-telegram {
    margin: 24px 0 12px; border: 1px solid var(--line); border-radius: 17px;
    background: linear-gradient(115deg, rgba(91, 190, 255, .09), rgba(129, 98, 237, .07));
  }
  .heading {
    all: unset; box-sizing: border-box; width: 100%; padding: 14px 16px; border-radius: 16px;
    display: flex; justify-content: space-between; align-items: center; gap: 12px; cursor: pointer;
  }
  .heading:focus-visible { outline: 2px solid #aaa6ff; }
  .heading b { font-size: 14px; }
  small, p, label { color: var(--ink3); font-size: 12px; line-height: 1.5; overflow-wrap: anywhere; }
  small { display: block; margin-top: 3px; }
  p { margin: 0; }
  .details { display: grid; gap: 12px; padding: 0 16px 16px; justify-items: start; }
  .signal { font-size: 19px; color: var(--mute); }
  .signal.connected { font-size: 12px; max-width: 38%; overflow-wrap: anywhere; }
  .account, .signal.connected { color: #84e8c5; }
  .keys { display: grid; grid-template-columns: minmax(95px, 1fr) minmax(140px, 2fr); gap: 9px; width: 100%; }
  .fld { width: 100%; display: block; min-width: 0; margin-top: 5px; box-sizing: border-box; }
  .remember { display: flex; align-items: center; gap: 8px; cursor: pointer; }
  .remember input { accent-color: #ac8bff; }
  .actions { display: flex; flex-wrap: wrap; gap: 8px; }
  .scan { display: flex; align-items: center; flex-wrap: wrap; gap: 15px; }
  .scan img { image-rendering: pixelated; width: 164px; height: 164px; border-radius: 6px; }
  .scan p { flex: 1 1 160px; }
  .trouble { color: #ffc7a5; }
</style>

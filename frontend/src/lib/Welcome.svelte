<script lang="ts">
  import QuitButton from './QuitButton.svelte';
  // First run: the provider, then what she may use. Everything that listens,
  // looks or goes online stays off until the user turns it on here or later.
  import { tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import Avatar from './Avatar.svelte';
  import LanguagePicker from './LanguagePicker.svelte';
  import Switch from './Switch.svelte';
  import { dragRegion } from './drag';
  import { t } from './i18n';
  import Backup from './settings/Backup.svelte';
  import Providers from './settings/Providers.svelte';

  let { name, ondone }: { name: string; ondone: () => void } = $props();

  let width = $state(0);
  let height = $state(0);
  const wide = $derived(width >= 900 && height >= 590);
  type Step = 'provider' | 'privacy' | 'restore';
  let step = $state<Step>('provider');
  let panel: HTMLElement;
  let providerForm = $state<{ save: () => Promise<boolean> }>();
  let providerBox = $state<HTMLDetailsElement>();
  let providerDirty = $state(false);
  let providerBusy = $state(false);
  let proceeding = $state(false);

  async function continueSetup() {
    if (proceeding || providerBusy) return;
    proceeding = true;
    try {
      if (providerDirty) {
        if (!providerBox) return;
        providerBox.open = true;
        if (!(await providerForm?.save())) {
          await tick();
          // Keep the error and retry together whenever they fit below the
          // sticky title. If another section is open, show the error first.
          const failure = panel?.querySelector<HTMLElement>('.form .status.bad');
          const nav = panel?.querySelector<HTMLElement>('.nav');
          if (failure && nav) {
            const span = nav.getBoundingClientRect().bottom - failure.getBoundingClientRect().top;
            if (span <= panel.clientHeight - 88) panel.scrollTop = panel.scrollHeight;
            else failure.scrollIntoView({ block: 'center', behavior: 'instant' });
          }
          return;
        }
      }
      show('privacy');
    } finally {
      proceeding = false;
    }
  }

  function show(next: Step) {
    step = next;
    panel.scrollTo(0, 0);
  }
  let web = $state(false);
  let screen = $state(false);
  let mic = $state(false);
  let wake = $state(false);
  let heard = $state('');
  let note = $state('');
  let listening = $state(false);

  async function setWeb(v: boolean) {
    web = v;
    await invoke('set_web_enabled', { value: v }).catch((e) => (note = String(e)));
  }

  async function setScreen(v: boolean) {
    screen = v;
    await invoke('set_screen_enabled', { value: v }).catch((e) => (note = String(e)));
  }

  async function setMic(v: boolean) {
    mic = v;
    if (!v) wake = false;
    await invoke('set_microphone_enabled', { value: v }).catch((e) => (note = String(e)));
  }

  async function setWake(v: boolean) {
    wake = v;
    await invoke('set_wake', { enabled: v, phrase: name }).catch((e) => {
      wake = false;
      note = String(e);
    });
  }

  async function testMic() {
    note = '';
    heard = '';
    listening = true;
    try {
      heard = await invoke<string>('test_microphone');
    } catch (e) {
      if (String(e)) note = String(e);
    } finally {
      listening = false;
    }
  }

  async function finish() {
    try {
      await invoke('finish_onboarding');
      ondone();
    } catch (e) {
      note = String(e);
    }
  }

  async function startLocal() {
    try {
      await invoke('set_cloud_access', { ask: false });
      await finish();
    } catch (e) {
      note = String(e);
    }
  }
</script>

<div class="wel" class:wide bind:clientWidth={width} bind:clientHeight={height}>
  <div class="exit" use:dragRegion><QuitButton /></div>
  <aside class="side">
    <div class="who" use:dragRegion>
      {#if wide}
        <div class="portrait"><Avatar view="full" emotion="joy" /></div>
      {:else}
        <Avatar view="head" emotion="joy" size={56} />
      {/if}
    </div>
    <b>{t('welcome.hello', { name })}</b>
    <p>{t('welcome.lead')}</p>
    <ol>
      <li class:on={step === 'provider'}>{t('welcome.step_provider')}</li>
      <li class:on={step === 'privacy'}>{t('welcome.step_privacy')}</li>
    </ol>
    <LanguagePicker {name} compact />
  </aside>

  <section class="page" bind:this={panel}>
    {#if step === 'restore'}
      <header class="page-title" use:dragRegion><h3>{t('backup.title')}</h3></header>
      <Backup {name} mode="import" />
      <div class="nav">
        <button class="link" onclick={() => show('provider')}>{t('backup.welcome_back')}</button>
      </div>
    {:else if step === 'provider'}
      <header class="page-title" use:dragRegion><h3>{t('welcome.step_provider')}</h3></header>
      <div class="local">
        <button class="bt pri" onclick={startLocal}>{t('welcome.local')}</button>
        <span>{t('welcome.local_hint', { name })}</span>
      </div>
      <details bind:this={providerBox}>
        <summary>{t('welcome.connect')}</summary>
        <p class="lead">{t('welcome.provider_lead')}</p>
        <Providers onboarding bind:this={providerForm} bind:dirty={providerDirty} bind:busy={providerBusy} />
      </details>
    {:else}
      <header class="page-title" use:dragRegion><h3>{t('welcome.step_privacy')}</h3></header>
      <p class="lead">{t('welcome.privacy_lead')}</p>
      <div class="stack">
        <Switch checked={web} title={t('tools.web')} sub={t('tools.web_sub')} onchange={setWeb} />
        <Switch checked={screen} title={t('tools.screen')} sub={t('tools.screen_sub')} onchange={setScreen} />
        <Switch checked={mic} title={t('voice.mic')} sub={t('welcome.mic_sub')} onchange={setMic} />
        {#if mic}
          <Switch checked={wake} title={t('voice.wake', { name })} sub={t('voice.wake_sub', { name })} onchange={setWake} />
          <div class="row">
            <button class="bt" onclick={testMic} disabled={listening}>{t(listening ? 'welcome.say' : 'voice.mic_test')}</button>
            {#if heard}<span class="ok">{t('voice.heard', { text: heard })}</span>{/if}
          </div>
        {/if}
      </div>
    {/if}
    {#if step !== 'restore'}
      {#if note}<p class="err">{note}</p>{/if}
      <div class="nav">
        {#if step === 'privacy'}<button class="bt" onclick={() => show('provider')}>{t('welcome.back')}</button>{/if}
        {#if step === 'provider'}<button class="link" onclick={() => show('restore')}>{t('backup.welcome_link')}</button>{/if}
        <span class="grow"></span>
        {#if step === 'provider'}
          <button class="bt pri" disabled={providerBusy || proceeding} onclick={continueSetup}>
            {t(providerDirty ? 'welcome.save_next' : 'welcome.next')}
          </button>
        {:else}
          <button class="bt pri" onclick={finish}>{t('welcome.done')}</button>
        {/if}
      </div>
    {/if}
  </section>
</div>

<style>
  .wel {
    position: relative;
    display: grid;
    grid-template-columns: 208px minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
    width: 100%;
    height: 100%;
    text-align: left;
    background: var(--panel);
  }
  .exit {
    position: absolute;
    z-index: 3;
    right: 14px;
    top: 10px;
  }
  .side {
    padding: 18px 15px;
    overflow-y: auto;
    border-right: 1px solid var(--line);
    background: linear-gradient(180deg, var(--deep-a), var(--deep-b));
  }
  .who {
    margin-bottom: 14px;
  }
  .side b {
    display: block;
    font-size: 18px;
    font-weight: 800;
    margin-bottom: 6px;
  }
  .side p {
    margin: 0 0 18px;
    font-size: 13px;
    color: var(--mute);
    line-height: 1.5;
  }
  ol {
    margin: 0;
    padding-left: 18px;
    font-size: 13px;
    color: var(--dim);
    display: grid;
    gap: 8px;
  }
  li.on {
    color: #fff;
    font-weight: 700;
  }
  .page {
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
    padding: 0 18px 18px;
    scroll-padding-top: 62px;
    display: flex;
    flex-direction: column;
  }
  .page > * { flex: none; }
  .page-title {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    position: sticky;
    top: 0;
    z-index: 2;
    background: var(--panel);
    padding: 14px 40px 10px 0;
  }
  h3 {
    margin: 0;
    font-size: 19px;
    font-weight: 800;
  }
  .lead {
    margin: 0 0 16px;
    color: var(--mute);
    font-size: 13.5px;
  }
  details {
    border: 1px solid var(--line2);
    border-radius: 16px;
    padding: 0 16px;
    background: rgb(255 255 255 / 2%);
  }
  details[open] { padding-bottom: 16px; }
  summary {
    cursor: pointer;
    font-weight: 700;
    padding: 16px 0;
    font-size: 14px;
    color: var(--ink-v);
  }
  summary:focus-visible { outline: 2px solid var(--v); }
  .local {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
    padding: 14px;
    margin: 8px 0 16px;
    background: rgba(var(--v-rgb), 0.11);
    border: 1px solid rgba(var(--v-rgb), 0.26);
    border-radius: 16px;
    color: var(--ink2);
    font-size: 12px;
    line-height: 1.48;
  }
  .local span { flex: 1 1 200px; }
  .stack {
    display: grid;
    gap: 10px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .ok {
    font-size: 13px;
    color: var(--ok);
    user-select: text;
  }
  .err {
    margin: 10px 2px 0;
    font-size: 12.5px;
    color: var(--bad);
    user-select: text;
  }
  .nav {
    padding-top: 20px;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
  }
  .grow {
    flex: 1;
  }
  .link {
    all: unset;
    cursor: pointer;
    font-size: 13px;
    color: var(--mute);
  }
  .link:hover {
    color: #fff;
  }
  .wel.wide {
    grid-template-columns: clamp(300px, 33%, 510px) minmax(0, 1fr);
  }
  .wide .side {
    --inset: clamp(26px, 3vw, 50px);
    padding: 0 var(--inset) 24px;
  }
  .wide .who {
    position: relative;
    overflow: clip;
    margin: 0 calc(-1 * var(--inset)) 22px;
    height: clamp(220px, 47%, 510px);
    background: var(--deep-a) url('../assets/home/studio.png') center / cover;
    mask-image: linear-gradient(black 77%, transparent);
  }
  .portrait {
    position: absolute;
    top: 7%;
    left: 50%;
    translate: -50% 0;
    width: min(86%, 35vh, 380px);
  }
  .wide .side b { font-size: clamp(23px, 2.1vw, 34px); line-height: 1.2; }
  .wide .side p { margin: 12px 0 24px; font-size: 14px; }
  .wide ol { font-size: 14px; }
  .wide .page {
    padding: 0 max(44px, (100% - 680px) / 2) 28px;
    scroll-padding-top: 84px;
  }
  .wide .page-title { margin-top: auto; padding: 22px 12px 16px 0; }
  .wide .nav { margin-bottom: auto; padding-top: 26px; }
  .wide h3 { font-size: clamp(25px, 2.3vw, 34px); line-height: 1.25; }
  .wide .local {
    flex-direction: column;
    align-items: flex-start;
    gap: 14px;
    padding: 22px;
    font-size: 14px;
    line-height: 1.6;
  }
  .wide .local span { flex: none; }
  .wide .local .bt { height: 42px; padding-inline: 20px; font-size: 14px; }
  .wide summary { padding: 20px 4px; }
</style>

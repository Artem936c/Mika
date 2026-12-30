<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { emit, listen } from '@tauri-apps/api/event';
  import { t } from '../i18n';
  import Icon from '../Icon.svelte';
  let { selected = '' }: {selected?:string} = $props();
  type Profile = {quiet:boolean; home:null|{name:string;source:'voice'|'chat'|'settings'}};
  let info = $state<Profile | null>(null);
  let saving = $state(false);
  let error = $state('');
  let seq = 0;

  async function load() {
    const id = ++seq;
    const data = await invoke<Profile | null>('mic_profile').catch(() => null);
    if (seq === id) info = data;
  }
  async function apply(action:string, name?:string) {
    if (saving) return;
    saving = true;
    error = '';
    try {
      if (!await invoke<boolean>('mic_preference', {action, name})) { error = t('coach.error'); return; }
      if (action === 'explain' || action === 'home') {
        await emit('mika://ui', { action: 'open_mic_lesson' });
      } else await load();
    } catch { error = t('coach.error'); }
    finally { saving = false; }
  }
  onMount(() => {
    const off = listen<{action?:string}>('mika://ui', e => {
      if (e.payload.action === 'settings_changed') void load();
    });
    void load();
    return () => { seq++; void off.then(f => f()).catch(() => {}); };
  });
</script>

{#if info}
  {@const p = info}
  <section data-speech-profile aria-label={t('coach.profile')}>
    <strong>{t('coach.profile')}</strong>
    <p>{p.quiet ? t('coach.helpQuiet') : t('coach.intro')}</p>
    <div class="row">
      <button data-explain onclick={() => apply('explain')} disabled={saving}><Icon name="mic" size={14}/>{t('coach.explain')}</button>
      <button data-quiet aria-pressed={p.quiet} onclick={() => apply(p.quiet ? 'resume' : 'quiet')} disabled={saving}>
        <Icon name={p.quiet ? 'vol' : 'mute'} size={14}/>{t(p.quiet ? 'coach.callOff' : 'coach.callOn')}
      </button>
    </div>
    {#if p.home}
      {@const home = p.home}
      <div class="row saved">
        <div><b>{t('coach.home')} · {home.name}</b><small>{t(`coach.from.${home.source}`)}</small></div>
        <button disabled={saving} onclick={() => apply('home')}>{t('coach.homeUse')}</button>
        <button data-forget aria-label={t('coach.forget')} title={t('coach.forget')} disabled={saving}
          onclick={() => apply('forget',home.name)}><Icon name="trash" size={14}/></button>
      </div>
    {/if}
    {#if selected && selected !== p.home?.name}
      <button class="link" disabled={saving} onclick={() => apply('remember',selected)}>{t('coach.remember')}</button>
    {/if}
    {#if error}<p role="alert">{error}</p>{/if}
  </section>
{/if}

<style>
  section {border:1px solid var(--line2); background:rgba(var(--v-rgb),.06); padding:14px; border-radius:14px; margin:12px 0; font-size:13px}
  p,small {color:var(--ink3); font-size:12px; margin:5px 0 11px; line-height:1.5}
  .row {display:flex; flex-wrap:wrap; gap:7px; align-items:center}
  .saved {border-top:1px solid var(--line2); margin-top:12px; padding-top:12px}
  .saved div {flex:1 0 120px; min-width:0; overflow-wrap:anywhere}
  .saved small {display:block; margin:2px 0 0}
  button {display:inline-flex; align-items:center; gap:6px; color:var(--ink); background:var(--raised);
    border:1px solid var(--line2); border-radius:9px; font-size:12px; padding:7px 10px; cursor:pointer; font-weight:700}
  button:hover,button[aria-pressed="true"] {border-color:var(--v); color:var(--ink-v)}
  button:disabled {opacity:.6}
  .link {color:var(--ink-v); padding:9px 0 0; background:none; border:none}
  [role="alert"] {color:var(--warn)}
</style>

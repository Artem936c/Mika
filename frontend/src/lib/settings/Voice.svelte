<script lang="ts">
  import MicProfile from './MicProfile.svelte';
  import ModelPicker from './ModelPicker.svelte';
  import VoiceSample from './VoiceSample.svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen as onEvent } from '@tauri-apps/api/event';
  import { onMount } from 'svelte';
  import Switch from '../Switch.svelte';
  import { t } from '../i18n';

  type Engine = 'windows' | 'provider';
  /** Who hears the name and the stop words (decision 0048). */
  type WakeEngine = 'auto' | 'sherpa' | 'vosk' | 'windows';
  const WAKE_ENGINES: WakeEngine[] = ['auto', 'sherpa', 'vosk', 'windows'];
  /** The line under the switch: which engine listens now. */
  function wakeOnKey(used: WakeEngine): 'voice.wake_on_sherpa' | 'voice.wake_on_vosk' | 'voice.wake_on' {
    if (used === 'sherpa') return 'voice.wake_on_sherpa';
    if (used === 'vosk') return 'voice.wake_on_vosk';
    return 'voice.wake_on';
  }
  interface VoiceSettings {
    speak_replies: boolean;
    voice: string;
    rate: number;
    voices: { name: string; language: string }[];
    has_russian: boolean;
    tts: Engine;
    tts_model: string;
    tts_voice: string;
    tts_cache: boolean;
    tts_cache_bytes: number;
    stt_model: string;
    stt_language: string;
    speech_base_url: string;
    has_speech_key: boolean;
    llm_base_url: string;
    microphone_enabled: boolean;
    microphone_found: boolean;
    listen_shortcut: string;
    input_device: string;
    input_devices: string[];
    wake_enabled: boolean;
    wake_phrase: string;
    wake_status: string;
    vosk_installed: boolean;
    vosk_downloading: boolean;
    vosk_bytes: number;
    sherpa_installed: boolean;
    sherpa_downloading: boolean;
    sherpa_bytes: number;
    wake_engine: WakeEngine;
    wake_engine_used: WakeEngine;
    follow_up: boolean;
    continuous: boolean;
    local_recognition: boolean;
    tiny_installed: boolean;
    tiny_asr: boolean;
    spellings: {heard:string; written:string}[];
    quick: boolean;
    duck_media: boolean;
    tts_style: string;
    tone_by_mood: boolean;
    brief_long: boolean;
    tts_expressive: boolean;
    expressive_model: boolean;
    mood_directions: boolean;
  }

  let { name }: { name: string } = $props();

  let s = $state<VoiceSettings | null>(null);
  let key = $state('');
  let note = $state('');
  let noteKind = $state<'ok' | 'bad' | ''>('');
  let heard = $state('');
  let listening = $state(false);

  let voskShare = $state(0);
  let sherpaShare = $state(0);

  onMount(() => {
    invoke<VoiceSettings>('get_voice_settings').then((v) => (s = v), fail);
    const off = onEvent<number>('vosk-progress', (e) => (voskShare = e.payload));
    const offSherpa = onEvent<number>('sherpa-progress', (e) => (sherpaShare = e.payload));
    return () => {
      off.then((f) => f());
      offSherpa.then((f) => f());
    };
  });

  async function setFollowUp(v: boolean) {
    if (!s) return;
    try {
      await invoke('set_follow_up', { value: v });
      s.follow_up = v;
      if (!v) s.continuous = false;
    } catch (e) {
      fail(e);
    }
  }

  let heardWord = $state('');
  let written = $state('');
  let saving = $state(false);
  const engine = $derived(s?.tiny_asr ? 'tinyasr' : s?.local_recognition ? 'vosk' : 'auto');
  // Match TinyASR's locale handling without overwriting an existing provider language.
  const tinyLanguage = $derived((s?.stt_language.trim() || 'ru').split(/[-_]/)[0].toLowerCase());
  const tinySupported = $derived(['ru', 'en', 'uk'].includes(tinyLanguage));
  const canHear = $derived(s && (engine === 'tinyasr' ? s.tiny_installed && tinySupported : engine === 'vosk' ? s.vosk_installed :
    (s.tiny_installed || s.vosk_installed || !!s.stt_model.trim())));
  async function setConversation(continuous: boolean, next: string, language: string | null = null) {
    if (!s) return;
    try {
      const localRecognition = next !== 'auto', tinyAsr = next === 'tinyasr';
      await invoke('set_conversation', { continuous, localRecognition, tinyAsr, tinyLanguage: language });
      s.tiny_asr = tinyAsr;
      if (language) s.stt_language = language;
      heard = '';
      s.continuous = continuous;
      s.local_recognition = localRecognition;
      if (continuous) s.follow_up = true;
    } catch (e) { fail(e); }
  }

  async function spelling(remove?: string) {
    if (!s || saving) return;
    saving = true;
    try {
      s.spellings = await invoke('edit_spelling', { heard: remove ?? heardWord.trim(), written: remove ? null : written.trim() });
      if (!remove) { heardWord = ''; written = ''; }
    } catch (e) { fail(e); }
    finally { saving = false; }
  }

  async function setQuick(v: boolean) {
    if (!s) return;
    try {
      await invoke('set_quick_commands', { value: v });
      s.quick = v;
    } catch (e) {
      fail(e);
    }
  }

  async function setDuck(v: boolean) {
    if (!s) return;
    try {
      await invoke('set_duck_media', { value: v });
      s.duck_media = v;
    } catch (e) {
      fail(e);
    }
  }

  async function saveStyle(mood?: boolean) {
    if (!s) return;
    try {
      const toneByMood = mood ?? s.tone_by_mood;
      await invoke('set_voice_style', { style: s.tts_style, toneByMood });
      s.tone_by_mood = toneByMood;
    } catch (e) {
      fail(e);
    }
  }

  async function setBrief(v: boolean) {
    if (!s) return;
    try {
      await invoke('set_brief_speech', { value: v });
      s.brief_long = v;
    } catch (e) {
      fail(e);
    }
  }

  async function setExpressive(v: boolean) {
    if (!s) return;
    try {
      await invoke('set_expressive_speech', { value: v });
      s.tts_expressive = v;
    } catch (e) {
      fail(e);
    }
  }

  async function setMoodDirections(v: boolean) {
    if (!s) return;
    try {
      await invoke('set_mood_directions', { value: v });
      s.mood_directions = v;
    } catch (e) {
      fail(e);
    }
  }

  async function installVosk() {
    if (!s) return;
    s.vosk_downloading = true;
    voskShare = 0;
    try {
      s.wake_status = await invoke<string>('install_vosk');
      s = await invoke<VoiceSettings>('get_voice_settings');
    } catch (e) {
      fail(e);
      if (s) s.vosk_downloading = false;
    }
  }

  async function removeVosk() {
    if (!s) return;
    try {
      s.wake_status = await invoke<string>('remove_vosk');
      s = await invoke<VoiceSettings>('get_voice_settings');
    } catch (e) {
      fail(e);
    }
  }

  const voskSize = $derived(s ? Math.round(s.vosk_bytes / (1024 * 1024)) : 0);

  async function installSherpa() {
    if (!s) return;
    s.sherpa_downloading = true;
    sherpaShare = 0;
    try {
      s.wake_status = await invoke<string>('install_sherpa');
      s = await invoke<VoiceSettings>('get_voice_settings');
    } catch (e) {
      fail(e);
      if (s) s.sherpa_downloading = false;
    }
  }

  async function removeSherpa() {
    if (!s) return;
    try {
      s.wake_status = await invoke<string>('remove_sherpa');
      s = await invoke<VoiceSettings>('get_voice_settings');
    } catch (e) {
      fail(e);
    }
  }

  async function setWakeEngine(engine: WakeEngine) {
    if (!s) return;
    try {
      s.wake_status = await invoke<string>('set_wake_engine', { engine });
      s = await invoke<VoiceSettings>('get_voice_settings');
    } catch (e) {
      fail(e);
    }
  }

  const sherpaSize = $derived(s ? Math.round(s.sherpa_bytes / (1024 * 1024)) : 0);

  function fail(e: unknown) {
    note = String(e);
    noteKind = 'bad';
  }

  async function setSpeak(v: boolean) {
    if (!s) return;
    try {
      await invoke('set_speak_replies', { value: v });
      s.speak_replies = v;
    } catch (e) {
      fail(e);
    }
  }

  async function setMic(v: boolean) {
    if (!s) return;
    try {
      await invoke('set_microphone_enabled', { value: v });
      s.microphone_enabled = v;
    } catch (e) {
      fail(e);
    }
  }

  async function setWake(enabled: boolean) {
    if (!s) return;
    try {
      s.wake_status = await invoke<string>('set_wake', { enabled, phrase: s.wake_phrase });
      s.wake_enabled = enabled;
    } catch (e) {
      fail(e);
    }
  }

  const wakeNote = $derived.by(() => {
    if (!s || !s.wake_enabled) return '';
    if (!s.microphone_enabled) return t('voice.wake_needs_mic');
    if (s.wake_status === 'on' || s.wake_status === 'starting') {
      return t(wakeOnKey(s.wake_engine_used), { name: s.wake_phrase });
    }
    return s.wake_status;
  });

  async function applyWindows() {
    if (!s) return;
    try {
      await invoke('set_voice', { voice: s.voice, rate: s.rate });
    } catch (e) {
      fail(e);
    }
  }

  async function saveSpeech(): Promise<boolean> {
    if (!s) return false;
    try {
      // The reply says whether the saved model understands speech marks.
      const marks = await invoke<unknown>('save_speech_settings', {
        tts: s.tts,
        ttsModel: s.tts_model,
        ttsVoice: s.tts_voice,
        sttModel: s.stt_model,
        sttLanguage: s.stt_language,
        baseUrl: s.speech_base_url,
        inputDevice: s.input_device,
        apiKey: key ? key : null,
      });
      if (typeof marks === 'boolean') s.expressive_model = marks;
      if (key) s.has_speech_key = true;
      key = '';
      note = t('providers.saved');
      noteKind = 'ok';
      return true;
    } catch (e) {
      fail(e);
      return false;
    }
  }

  async function setCache(v: boolean) {
    if (!s) return;
    try {
      await invoke('set_tts_cache', { value: v });
      s.tts_cache = v;
    } catch (e) {
      fail(e);
    }
  }

  async function clearCache() {
    if (!s) return;
    try {
      s.tts_cache_bytes = await invoke<number>('clear_speech_cache');
    } catch (e) {
      fail(e);
    }
  }

  const cacheSize = $derived(s ? (s.tts_cache_bytes / (1024 * 1024)).toFixed(1) : '0');

  async function setEngine(engine: Engine) {
    if (!s) return;
    s.tts = engine;
    await saveSpeech();
  }

  async function testVoice() {
    await applyWindows();
    if (!(await saveSpeech())) return;
    note = '';
    // With expressive speech on, the phrase carries voice marks to hear them.
    // The same conditions as `VoiceConfig::expressive` in the core.
    const marked = s?.tts === 'provider' && s.tts_expressive && s.expressive_model && s.speak_replies;
    invoke('test_voice', { text: t(marked ? 'voice.test_phrase_expressive' : 'voice.test_phrase', { name }) });
  }

  interface VoiceList {
    voices: string[];
    source: 'provider' | 'known' | 'none';
  }
  let voicesOpen = $state(false);
  let voices = $state<VoiceList | null>(null);

  async function toggleVoices() {
    voicesOpen = !voicesOpen;
    if (!voicesOpen || !s) return;
    voices = null;
    try {
      voices = await invoke<VoiceList>('list_voices', { model: s.tts_model, baseUrl: s.speech_base_url || null });
    } catch (e) {
      voicesOpen = false;
      fail(e);
    }
  }

  async function listen(v: string) {
    if (!s) return;
    s.tts_voice = v;
    await testVoice();
  }

  async function testMic() {
    if (listening) {
      // A second press ends the phrase early.
      invoke('test_microphone').catch(() => {});
      return;
    }
    if (engine !== 'tinyasr' && !(await saveSpeech())) return;
    note = '';
    heard = '';
    listening = true;
    try {
      const text = await invoke<string>('test_microphone');
      if (text) heard = text;
    } catch (e) {
      if (String(e)) fail(e);
    } finally {
      listening = false;
    }
  }
</script>

{#snippet micTest()}
  <button class="bt" data-mic-test onclick={testMic} disabled={!s?.microphone_enabled || !canHear}>
    {t(listening ? 'voice.mic_stop' : 'voice.mic_test')}
  </button>
{/snippet}

{#if s}
  <VoiceSample disabled={listening} />
  <Switch checked={s.speak_replies} title={t('voice.speak')} sub={t('voice.speak_sub')} onchange={setSpeak} />

  <div class="lbl top">{t('voice.engine')}</div>
  <div class="seg" role="radiogroup" aria-label={t('voice.engine')}>
    <button role="radio" aria-checked={s.tts === 'windows'} class:on={s.tts === 'windows'} onclick={() => setEngine('windows')}>
      {t('voice.engine_windows')}
    </button>
    <button role="radio" aria-checked={s.tts === 'provider'} class:on={s.tts === 'provider'} onclick={() => setEngine('provider')}>
      {t('voice.engine_provider')}
    </button>
  </div>

  {#if s.tts === 'windows'}
    {#if s.voices.length === 0}
      <p class="warn">{t('voice.none')}</p>
    {:else}
      <div class="lbl top">{t('voice.voice')}</div>
      <select class="fld" bind:value={s.voice} onchange={applyWindows}>
        <option value="">{t('voice.voice_auto')}</option>
        {#each s.voices as v (v.name)}
          <option value={v.name}>{v.name} · {v.language}</option>
        {/each}
      </select>
      {#if !s.has_russian}<p class="warn">{t('voice.no_russian')}</p>{/if}
      <div class="lbl top">{t('voice.rate')} · {s.rate.toFixed(1)}</div>
      <input class="rate" type="range" min="0.5" max="2" step="0.1" bind:value={s.rate} onchange={applyWindows} aria-label={t('voice.rate')} />
    {/if}
  {:else}
    <p class="hint">{t('voice.provider_sub')}</p>
    <div class="lab">
      <span class="lbl">{t('voice.tts_model')}</span>
      <ModelPicker bind:value={s.tts_model} purpose="tts" baseUrl={s.speech_base_url} placeholder="google/gemini-3.8-flash-lite-tts" />
    </div>
    <div class="lab">
      <span class="lbl">{t('voice.tts_voice')}</span>
      <div class="vrow">
        <input class="fld" bind:value={s.tts_voice} placeholder="Kore" spellcheck="false" />
        <button class="bt" class:on={voicesOpen} onclick={toggleVoices}>{t('voices.browse')}</button>
      </div>
      {#if voicesOpen}
        {#if voices === null}
          <p class="hint">{t('models.loading')}</p>
        {:else}
          <p class="hint">{t(`voices.${voices.source}`)}</p>
          <div class="voices">
            {#each voices.voices as v (v)}
              <span class="vc" class:on={s.tts_voice === v}>
                <button class="vname" onclick={() => s && (s.tts_voice = v)}>{v}</button>
                <button class="vplay" title={t('voices.listen')} aria-label={t('voices.listen')} onclick={() => listen(v)}>▶</button>
              </span>
            {/each}
          </div>
        {/if}
      {/if}
    </div>
    <div class="lab">
      <span class="lbl">{t('voice.style')}</span>
      <textarea class="fld style" rows="2" maxlength="500" bind:value={s.tts_style} placeholder={t('voice.style_placeholder')} onchange={() => saveStyle()}></textarea>
      <p class="hint">{t('voice.style_sub')}</p>
    </div>
    <Switch checked={s.tts_expressive} title={t('voice.expressive')} sub={t('voice.expressive_sub')} onchange={setExpressive} />
    {#if s.tts_expressive && !s.expressive_model}<p class="warn">{t('voice.expressive_other_model')}</p>{/if}
    <Switch checked={s.mood_directions} title={t('voice.mood_dir')} sub={t('voice.mood_dir_sub')} onchange={setMoodDirections} />
    {#if s.mood_directions && !(s.tts_expressive && s.expressive_model)}<p class="warn">{t('voice.mood_dir_needs')}</p>{/if}
    <Switch checked={s.tts_cache} title={t('voice.cache')} sub={t('voice.cache_sub', { size: cacheSize })} onchange={setCache} />
  {/if}
  <Switch checked={s.brief_long} title={t('voice.brief')} sub={t('voice.brief_sub')} onchange={setBrief} />
  <Switch checked={s.tone_by_mood} title={t('voice.mood')} sub={t('voice.mood_sub')} onchange={(v) => saveStyle(v)} />
  <div class="acts">
    <button class="bt" onclick={testVoice}>{t('voice.test')}</button>
    {#if s.tts === 'provider' && s.tts_cache_bytes > 0}
      <button class="bt" onclick={clearCache}>{t('voice.cache_clear')}</button>
    {/if}
  </div>

  <div class="lbl sect">{t('voice.input')}</div>
  <Switch checked={s.microphone_enabled} title={t('voice.mic')} sub={t('voice.mic_sub', { shortcut: s.listen_shortcut })} onchange={setMic} />
  {#if !s.microphone_found}<p class="warn">{t('voice.mic_missing')}</p>{/if}
  {#if s.input_devices.length > 0}
    <label>
      <span class="lbl">{t('voice.device')}</span>
      <select class="fld" bind:value={s.input_device} onchange={saveSpeech}>
        <option value="">{t('voice.device_default')}</option>
        {#each s.input_devices as d (d)}
          <option value={d}>{d}</option>
        {/each}
      </select>
    </label>
  {/if}
  <MicProfile selected={s.input_device} />
  <Switch checked={s.wake_enabled} title={t('voice.wake', { name: s.wake_phrase })} sub={t('voice.wake_sub', { name: s.wake_phrase })} onchange={setWake} />
  <label>
    <span class="lbl">{t('voice.wake_phrase')}</span>
    <input class="fld short2" bind:value={s.wake_phrase} maxlength="40" onchange={() => s && setWake(s.wake_enabled)} />
  </label>
  <label>
    <span class="lbl">{t('voice.wake_engine')}</span>
    <select class="fld" value={s.wake_engine} onchange={(e) => setWakeEngine(e.currentTarget.value as WakeEngine)}>
      {#each WAKE_ENGINES as engine (engine)}
        <option value={engine}>{t(`voice.wake_engine_${engine}`)}</option>
      {/each}
    </select>
  </label>
  {#if s.wake_engine !== 'auto' && s.wake_engine !== s.wake_engine_used}
    <p class="warn">{t('voice.wake_engine_missing')}</p>
  {/if}
  {#if wakeNote}<p class="hint">{wakeNote}</p>{/if}
  <section class="conversation-settings">
    <Switch checked={s.follow_up} title={t('voice.follow_up')} sub={t('voice.follow_auto')} onchange={setFollowUp} />
    <Switch checked={s.continuous} title={t('voice.continuous')} sub={t('voice.continuous_sub')} onchange={(v) => s && setConversation(v, engine)} />
    <label>
      <span class="lbl">{t('voice.recognition')}</span>
      <select class="fld" data-recognizer value={engine} onchange={(e) => s && setConversation(s.continuous, e.currentTarget.value)}>
        <option value="auto">{t('voice.recognition_auto')}</option>
        <option value="tinyasr">{t('voice.recognition_tiny')}</option>
        <option value="vosk">{t('voice.recognition_vosk')}</option>
      </select>
    </label>
    <p class={canHear || engine === 'auto' ? 'hint' : 'warn'} data-engine-state aria-live="polite">
      {#if engine === 'tinyasr'}{!s.tiny_installed ? t('voice.tiny_missing') : !tinySupported ? t('voice.tiny_select') : t('voice.tiny_info')}
      {:else if engine === 'vosk'}{s.vosk_installed ? t('voice.local_only_sub') : t('voice.local_needs')}
      {:else}{t('voice.auto_info')}{/if}
    </p>
    {#if engine === 'tinyasr'}
      <div class="acts tiny-controls">
        <label>
          <span class="lbl">{t('voice.stt_language')}</span>
          <select class="fld" data-tiny-language value={tinyLanguage} disabled={listening}
            onchange={(e) => s && setConversation(s.continuous, engine, e.currentTarget.value)}>
            {#if !tinySupported}<option disabled value={tinyLanguage}>{s.stt_language}</option>{/if}
            <option value="ru">{t('voice.tiny_ru')}</option>
            <option value="en">{t('voice.tiny_en')}</option>
            <option value="uk">{t('voice.tiny_uk')}</option>
          </select>
        </label>
        {@render micTest()}
      </div>
      {#if s.tiny_installed && !s.microphone_enabled}<p class="hint">{t('voice.tiny_mic')}</p>{/if}
      {#if heard}<p class="heard">{t('voice.heard', { text: heard })}</p>{/if}
    {/if}
    <p class="hint">{t('voice.preview_sub')}</p>
    <div class="lbl top">{t('voice.lexicon')}</div>
    <p class="hint">{t('voice.lexicon_sub')}</p>
    <form class="terms" onsubmit={(e) => { e.preventDefault(); spelling(); }}>
      <label><span class="lbl">{t('voice.as_heard')}</span><input type="text" bind:value={heardWord} class="fld" maxlength="48" required /></label>
      <label><span class="lbl">{t('voice.as_spelled')}</span><input type="text" bind:value={written} class="fld" maxlength="48" required /></label>
      <button class="bt" data-save disabled={saving || heardWord.trim().length < 2 || written.trim().length < 2}>{t('voice.add_word')}</button>
    </form>
    {#if s.spellings?.length}
      <ul>
        {#each s.spellings as entry (entry.heard)}
          <li><span>{entry.heard} → <b>{entry.written}</b></span>
            <button class="bt" disabled={saving} onclick={() => spelling(entry.heard)}>{t('voice.del_word')}</button>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
  <Switch checked={s.duck_media} title={t('voice.duck')} sub={t('voice.duck_sub')} onchange={setDuck} />
  <Switch checked={s.quick} title={t('voice.quick')} sub={t('voice.quick_sub')} onchange={setQuick} />
  <div class="lbl top">{t('voice.sherpa')}</div>
  {#if s.sherpa_downloading}
    <p class="hint">{t('voice.vosk_loading', { share: sherpaShare })}</p>
  {:else if s.sherpa_installed}
    <p class="hint">{t('voice.sherpa_on', { size: sherpaSize })}</p>
    <div class="acts">
      <button class="bt" onclick={removeSherpa}>{t('voice.vosk_remove')}</button>
    </div>
  {:else}
    <p class="hint">{t('voice.sherpa_off')}</p>
    <div class="acts">
      <button class="bt" onclick={installSherpa}>{t('voice.vosk_get')}</button>
    </div>
  {/if}
  <div class="lbl top">{t('voice.vosk')}</div>
  {#if s.vosk_downloading}
    <p class="hint">{t('voice.vosk_loading', { share: voskShare })}</p>
  {:else if s.vosk_installed}
    <p class="hint">{t('voice.vosk_on', { size: voskSize })}</p>
    <div class="acts">
      <button class="bt" onclick={removeVosk}>{t('voice.vosk_remove')}</button>
    </div>
  {:else}
    <p class="hint">{t('voice.vosk_off')}</p>
    <div class="acts">
      <button class="bt" onclick={installVosk}>{t('voice.vosk_get')}</button>
    </div>
  {/if}
  {#if engine !== 'tinyasr'}
    <div class="lab">
      <span class="lbl">{t('voice.stt_model')}</span>
      <ModelPicker bind:value={s.stt_model} purpose="stt" baseUrl={s.speech_base_url} placeholder="qwen/qwen3-asr-0.6b" />
    </div>
    <label>
      <span class="lbl">{t('voice.stt_language')}</span>
      <input class="fld short" bind:value={s.stt_language} maxlength="8" placeholder="ru" spellcheck="false" />
    </label>
  {/if}

  <div class="lbl sect">{t('voice.provider')}</div>
  <label>
    <span class="lbl">{t('voice.base_url')}</span>
    <input class="fld" bind:value={s.speech_base_url} placeholder={s.llm_base_url} spellcheck="false" />
  </label>
  <label>
    <span class="lbl">{t('voice.key')}</span>
    <input class="fld" type="password" bind:value={key} placeholder={s.has_speech_key ? t('providers.key_saved') : ''} autocomplete="off" />
  </label>
  <div class="acts">
    <button class="bt pri" onclick={saveSpeech}>{t('providers.save')}</button>
    {#if engine !== 'tinyasr'}{@render micTest()}{/if}
  </div>
  {#if heard && engine !== 'tinyasr'}<p class="heard">{t('voice.heard', { text: heard })}</p>{/if}
{/if}
{#if note}<p class="note {noteKind}">{note}</p>{/if}

<style>
  .conversation-settings { display: grid; gap: 9px; min-width: 0; }
  .acts.tiny-controls { align-items: end; flex-wrap: wrap; }
  .tiny-controls label { flex: 1 1 180px; }
  .terms { display: flex; gap: 10px; align-items: end; flex-wrap: wrap; }
  .terms label { flex: 1 1 120px; min-width: 0; }
  .terms input { width: 100%; min-width: 0; }
  .conversation-settings ul { padding: 0; margin: 0; }
  .conversation-settings li { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 8px 0; border-bottom: 1px solid var(--line); }
  .conversation-settings li span { overflow-wrap: anywhere; }
  .top {
    margin-top: 18px;
  }
  .sect {
    margin-top: 26px;
    padding-top: 18px;
    border-top: 1px solid var(--line);
  }
  label,
  .lab {
    display: block;
  }
  label .lbl,
  .lab .lbl {
    display: block;
    margin: 12px 0 6px;
  }
  select.fld {
    appearance: none;
    cursor: pointer;
  }
  select.fld option {
    background: var(--raised);
  }
  .vrow {
    display: flex;
    gap: 8px;
  }
  .vrow .fld {
    flex: 1;
    min-width: 0;
  }
  .bt.on {
    border-color: rgba(var(--v-rgb), 0.55);
  }
  .voices {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 8px;
    max-height: 180px;
    overflow-y: auto;
  }
  .vc {
    display: inline-flex;
    border-radius: 10px;
    border: 1px solid var(--line);
    background: rgba(255, 255, 255, 0.03);
    overflow: hidden;
  }
  .vc.on {
    border-color: rgba(var(--v-rgb), 0.6);
    background: rgba(var(--v-rgb), 0.14);
  }
  .vc button {
    all: unset;
    cursor: pointer;
    padding: 5px 9px;
    font-size: 12.5px;
  }
  .vc .vplay {
    padding: 5px 8px;
    color: var(--mute);
    border-left: 1px solid var(--line);
  }
  .vc button:hover {
    background: rgba(255, 255, 255, 0.06);
  }
  .short {
    width: 120px;
  }
  .short2 {
    width: 220px;
  }
  .rate {
    width: 100%;
    margin-inline: 0;
    accent-color: var(--v);
  }
  .acts {
    display: flex;
    gap: 8px;
    margin-top: 14px;
  }
  .style {
    width: 100%;
    resize: vertical;
    font: inherit;
  }
  .hint {
    margin: 12px 2px 0;
    font-size: 12.5px;
    color: var(--dim);
  }
  .warn {
    margin: 10px 2px 0;
    font-size: 12.5px;
    color: var(--warn);
  }
  .heard {
    margin: 12px 2px 0;
    font-size: 13.5px;
    user-select: text;
  }
  .note {
    margin: 10px 2px 0;
    font-size: 12.5px;
    color: var(--mute);
    user-select: text;
  }
  .note.ok {
    color: var(--ok);
  }
  .note.bad {
    color: var(--bad);
  }
</style>

<script lang="ts">
  import QuitButton from './QuitButton.svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { talkingNow } from './model/voice.svelte';
  import { tick } from 'svelte';
  import Avatar from './Avatar.svelte';
  import AvFilesCard from './AvFilesCard.svelte';
  import BgJobCard from './BgJobCard.svelte';
  import Widget from './Widget.svelte';
  import { jobFeed } from './widgetFeed';
  import { dragRegion, toggleMaximize } from './drag';
  import ConfirmCard from './ConfirmCard.svelte';
  import Conversations from './Conversations.svelte';
  import CostCard from './CostCard.svelte';
  import DayCard from './DayCard.svelte';
  import FfmpegCard from './FfmpegCard.svelte';
  import Icon from './Icon.svelte';
  import ImageCard from './ImageCard.svelte';
  import PersonaMenu from './PersonaMenu.svelte';
  import ResearchCard from './ResearchCard.svelte';
  import SelectionCard from './SelectionCard.svelte';
  import ScreenAskCard from './ScreenAskCard.svelte';
  import type { ScreenAsk } from './hotkeys';
  import type { Selection, Rewrite } from './selection';
  import ReportProof from './papers/ReportProof.svelte';
  import TaskPanel from './TaskPanel.svelte';
  import type { TaskView } from './task';
  import MicLesson from './MicLesson.svelte';
  import VoiceNoteCard from './VoiceNoteCard.svelte';
  import WeatherCard from './WeatherCard.svelte';
  import type { Emotion } from './avatar';
  import { attachView, formatSeconds, inlineMarkup, type ChatItem, type PendingChip } from './chat';
  import type { Pending } from './confirm';
  import { t } from './i18n';
  import { AVATAR_COLUMN, stateLabel, type AssistantState } from './island';

  let {
    automatic = false,
    onpermissions,
    items,
    draft = $bindable(''),
    status,
    name,
    speak,
    screen,
    mic,
    pending,
    task = null,
    emotion,
    wide,
    windowed = false,
    needsSetup = false,
    crashed = false,
    onjournal = () => {},
    oncrashclose = () => {},
    onanswer,
    onreport,
    onsend,
    onstop,
    onclose,
    onsettings,
    onspeak,
    onscreen,
    onmic,
    onlisten,
    onwindowed,
    onnew,
    onswitched = () => {},
    ontaskhide = () => {},
    onpoke,
    selection = null,
    onselection = async () => null,
    onselectionpaste = async () => {},
    onselectionclose = () => {},
    screenAsk = null,
    onscreenaskclose = () => {},
    onskill = () => {},
  }: {
    automatic?: boolean;
    onpermissions: () => void;
    items: ChatItem[];
    status: AssistantState;
    name: string;
    speak: boolean;
    /** The user allowed looking at the screen. */
    screen: boolean;
    /** The user allowed the microphone. */
    mic: boolean;
    pending: Pending | null;
    /** Plan of the running multi-step task. */
    task?: TaskView | null;
    emotion: Emotion;
    /** Show the avatar column on the left. */
    wide: boolean;
    /** The chat lives in an ordinary window, not in the island. */
    windowed?: boolean;
    needsSetup?: boolean;
    /** The previous run was cut short: said once, with a way to the journal. */
    crashed?: boolean;
    onjournal?: () => void;
    oncrashclose?: () => void;
    onanswer: (a: 'once' | 'always' | 'deny') => void;
    onreport?:()=>void;
    onsend: (text: string) => void;
    onstop: () => void;
    onclose: () => void;
    onsettings: () => void;
    onspeak: (v: boolean) => void;
    onscreen: (v: boolean) => void;
    onmic: (v: boolean) => void;
    /** Start recording a phrase, or finish the running recording. */
    onlisten: () => void;
    /** Turn the island into an ordinary window, or back. */
    onwindowed: (v: boolean) => void;
    onnew: () => void;
    /** The list of conversations opened, made or deleted the open one (decision 0052). */
    onswitched?: () => void;
    /** Hide a finished task panel. */
    ontaskhide?: () => void;
    /** A click on the avatar. */
    onpoke?: (part: import('./model/touch').TouchPart | null) => Promise<unknown> | void;
    /** Text selected in another program, sent by the shortcut. */
    selection?: Selection | null;
    onselection?: (id: string, action: string) => Promise<Rewrite | null>;
    onselectionpaste?: (id: string, preview: string) => Promise<void>;
    onselectionclose?: (id: string) => void;
    /** A picture of a window that waits for the user's question. */
    screenAsk?: ScreenAsk | null;
    onscreenaskclose?: () => void;
    /** The chip under a reply: save the recording `id` as a skill (decision 0047). */
    onskill?: (id: number) => void;
    /** The unsent text; it outlives the chat when the island folds. */
    draft?: string;
  } = $props();

  let list: HTMLDivElement | undefined = $state();
  /** The list of conversations slides over the chat. */
  let conversations = $state(false);
  let input: HTMLTextAreaElement | undefined = $state();
  const busy = $derived(status !== 'idle');
  const phase = $derived(task && !task.finished ? task.order?.phase : undefined);
  const paused = $derived(phase === 'paused' || phase === 'waiting');
  const activity = $derived(phase ? t(`task.phase.${phase}`) : t(stateLabel(status)));

  // What makes the list longer at its end: a new row, more text in the last one, a card or a mark under it.
  // A row that only redraws itself must not pull the list down: a background job reports every second,
  // and the user may be reading further up.
  const tail = $derived.by(() => {
    const last = items[items.length - 1];
    return [items.length, last?.kind, last?.text.length, last?.data?.kind, last?.pending, last?.done, last?.attachments?.length].join('|');
  });

  $effect(() => {
    void tail;
    void pending;
    tick().then(() => list?.scrollTo({ top: list.scrollHeight }));
  });

  $effect(() => {
    input?.focus();
  });

  // The field grows with the text up to four lines.
  $effect(() => {
    void draft;
    if (!input) return;
    input.style.height = 'auto';
    input.style.height = `${Math.min(input.scrollHeight, 84)}px`;
  });

  // ---- attachments (decision 0053): the list lives in Rust, the chat only draws it ----

  /** Files that go with the next message. */
  let files: PendingChip[] = $state([]);
  /** Lines of the files refused just now. */
  let refused: string[] = $state([]);
  /** Say once that a picture goes to the provider of the model. */
  let pictureHint = $state(false);
  /** Files are dragged over the window. */
  let dropping = $state(false);
  /** Files being read: the dialog, a drop or a paste. */
  let reading = $state(0);
  let refusedTimer: ReturnType<typeof setTimeout> | undefined;
  const REFUSED_MS = 8000;

  function showFiles(view: unknown) {
    const v = attachView(view);
    files = v.items;
    pictureHint = v.hint;
    refused = v.refused;
    clearTimeout(refusedTimer);
    if (v.refused.length > 0) refusedTimer = setTimeout(() => (refused = []), REFUSED_MS);
  }

  function showRefused(e: unknown) {
    refused = [String(e)];
    clearTimeout(refusedTimer);
    refusedTimer = setTimeout(() => (refused = []), REFUSED_MS);
  }

  $effect(() => {
    invoke<unknown>('list_attachments').then(showFiles).catch(() => {});
    // Windows gives dropped files to the Rust side; the chat only lights up and waits for the list.
    const offs = [
      listen('attachments-changed', (e) => {
        reading = 0;
        showFiles(e.payload);
      }),
      listen('tauri://drag-enter', () => (dropping = true)),
      listen('tauri://drag-over', () => (dropping = true)),
      listen('tauri://drag-leave', () => (dropping = false)),
      listen<{ paths?: unknown[] }>('tauri://drag-drop', (e) => {
        dropping = false;
        if ((e.payload?.paths?.length ?? 0) > 0) reading += 1;
      }),
    ];
    return () => {
      clearTimeout(refusedTimer);
      for (const off of offs) off.then((stop) => stop()).catch(() => {});
    };
  });

  /** The paperclip: the Windows dialog. */
  async function pick() {
    reading += 1;
    try {
      showFiles(await invoke<unknown>('pick_attachments'));
    } catch (e) {
      showRefused(e);
    } finally {
      reading = Math.max(0, reading - 1);
    }
  }

  /** Ctrl+V with a picture or files: their bytes go to Rust. Plain text is pasted as always. */
  async function onpaste(e: ClipboardEvent) {
    const data = e.clipboardData;
    const pasted = [...(data?.files ?? [])];
    // Office puts a picture of copied text beside the text: the text wins.
    if (pasted.length === 0 || (data?.getData('text/plain') ?? '').trim() !== '') return;
    e.preventDefault();
    for (const file of pasted) {
      reading += 1;
      try {
        const bytes = new Uint8Array(await file.arrayBuffer());
        const name = encodeURIComponent(file.name || 'image.png');
        showFiles(await invoke<unknown>('attach_bytes', bytes, { headers: { 'x-name': name } }));
      } catch (err) {
        showRefused(err);
      } finally {
        reading = Math.max(0, reading - 1);
      }
    }
  }

  async function removeFile(id: number) {
    try {
      showFiles(await invoke<unknown>('remove_attachment', { id }));
    } catch (e) {
      showRefused(e);
    }
  }

  function submit() {
    const text = draft.trim();
    if (!text && files.length === 0) return;
    onsend(text);
    draft = '';
    // Rust takes the files with the message, and gives them back if it did not go.
    files = [];
    pictureHint = false;
    refused = [];
  }

  function onkey(e: KeyboardEvent) {
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      submit();
    } else if (e.key === 'Escape') {
      onclose();
    }
  }
</script>

<div class="chat" class:wide style:--avatar-column="{AVATAR_COLUMN}px">
  {#if wide}
    <div class="stagecol">
      <div class="girlbox">
        <div class="halo"></div>
        <Avatar view="full" {emotion} talking={talkingNow(status === 'speaking')} {onpoke} />
      </div>
      <div class="plate">
        <b>{name}</b>
        <span><i class="live" class:busy={busy && !paused} class:paused></i>{activity.toLowerCase()}</span>
      </div>
    </div>
  {/if}

  <div class="chatcol">
    <header class="cbar" use:dragRegion={{ ondouble: windowed ? toggleMaximize : undefined }} title={t('chat.drag_title')}>
      {#if !wide}
        <span title={activity}><Avatar view="head" {emotion} size={30} talking={talkingNow(status === 'speaking')} /></span>
      {/if}
      <button class="tg" class:on={speak} title={t('chat.speak_title')} aria-label={t('chat.speak')} aria-pressed={speak} onclick={() => onspeak(!speak)}>
        <Icon name={speak ? 'vol' : 'mute'} size={14} /><span>{t('chat.speak')}</span>
      </button>
      <button class="tg" class:on={mic} title={t('chat.mic_title')} aria-label={t('chat.mic')} aria-pressed={mic} onclick={() => onmic(!mic)}>
        <Icon name="mic" size={14} /><span>{t('chat.mic')}</span>
      </button>
      <button class="tg" class:on={screen} title={t('chat.screen_title')} aria-label={t('chat.screen')} aria-pressed={screen} onclick={() => onscreen(!screen)}>
        <Icon name="mon" size={14} /><span>{t('chat.screen')}</span>
      </button>
      <span class="grow"></span>
      <button class="ib" class:on={conversations} title={t('chat.conversations_title')} aria-label={t('chat.conversations')} aria-expanded={conversations} onclick={() => (conversations = !conversations)}><Icon name="chats" /></button>
      <PersonaMenu onedit={onsettings} />
      <button class="ib" title={t('chat.new_title')} aria-label={t('chat.new')} onclick={onnew}><Icon name="plus" /></button>
      <button
        class="ib"
        class:on={windowed}
        title={t(windowed ? 'chat.pin_title' : 'chat.unpin_title')}
        aria-label={t(windowed ? 'chat.pin' : 'chat.unpin')}
        aria-pressed={windowed}
        onclick={() => onwindowed(!windowed)}
      >
        <Icon name="out" />
      </button>
      <button class="ib" data-chat-settings title={t('chat.settings')} aria-label={t('chat.settings')} onclick={onsettings}><Icon name="set" /></button>
      {#if !windowed}
        <button class="ib" data-chat-collapse title={t('chat.close_title')} aria-label={t('chat.close')} onclick={onclose}><Icon name="chevron-down" /></button>
      {/if}
      <QuitButton />
    </header>

    {#if automatic}
      <button class="auto-access" title={t('permissions.frequency')} onclick={onpermissions} data-auto-access>
        <Icon name="shield" size={14}/>{t('permissions.active_all')}<Icon name="chevron-down" size={12}/>
      </button>
    {/if}
    {#if needsSetup}
      <div class="setup">
        <span>{t('chat.setup', { name })}</span>
        <button class="bt pri" onclick={onsettings}>{t('chat.setup_button')}</button>
      </div>
    {/if}
    {#if crashed}
      <div class="crash">
        <span>{t('journal.crash')}</span>
        <button class="link" onclick={onjournal}>{t('journal.crash_open')}</button>
        <button class="ib" title={t('journal.crash_close')} aria-label={t('journal.crash_close')} onclick={oncrashclose}><Icon name="x" size={13} /></button>
      </div>
    {/if}

    <div class="msgs" bind:this={list}>
      <div class="flow">
        {#if items.length === 0}
          <p class="empty">{t('chat.empty')}</p>
        {/if}
        {#each items as it, i (i)}
          {#if it.kind === 'user'}
            {#if it.text.trim() || !it.attachments?.length}
              <div class="bub u">{it.text}</div>
            {/if}
            {#if it.attachments?.length}
              <div class="uatt">
                {#each it.attachments as a, j (j)}
                  <span class="att" title={a.name}><Icon name={a.kind === 'image' ? 'image' : 'file'} size={13} /><span class="nm">{a.name}</span></span>
                {/each}
              </div>
            {/if}
          {:else if it.kind === 'assistant'}
            <!-- One line: the bubble keeps whitespace (pre-wrap). -->
            <div class="bub a" class:pending={it.pending}>{#each inlineMarkup(it.text) as s, j (j)}{#if s.kind === 'code'}<code>{s.text}</code>{:else if s.kind === 'bold'}<b>{s.text}</b>{:else}{s.text}{/if}{/each}</div>
            {#if it.offer !== undefined && !busy}
              {@const offer = it.offer}
              <button class="offer" title={t('chat.skill_offer_title')} onclick={() => onskill(offer)}><Icon name="star" size={13} /><span>{t('chat.skill_offer')}</span></button>
            {/if}
          {:else if it.kind === 'tool'}
            {#if it.data?.kind !== 'bg_job'}
            <div class="stp" class:fail={it.ok === false} title={it.name}>
              {#if it.pending}
                <span class="orb"></span>
              {:else}
                <Icon name={it.ok === false ? 'x' : 'check'} size={13} />
              {/if}
              {#if it.data?.kind === 'volume'}
                <span>{t('chat.volume', { was: it.data.was, level: it.data.level })}</span>
                <span class="vol"><i style:width="{it.data.level}%"></i></span>
              {:else}
                <span class="what">{it.text}</span>
              {/if}
              {#if it.pending && it.progress !== undefined}
                <span class="prog" role="progressbar" aria-valuenow={it.progress} aria-valuemin={0} aria-valuemax={100}><i style:width="{it.progress}%"></i></span>
                <span class="ms">{it.progress}%</span>
              {/if}
              {#if it.ms !== undefined}<span class="ms">· {t('chat.seconds', { value: formatSeconds(it.ms) })}</span>{/if}
            </div>
            {/if}
            {#if it.data?.kind === 'weather'}
              <WeatherCard data={it.data} />
            {:else if it.data?.kind === 'image'}
              <ImageCard path={it.data.path} />
            {:else if it.data?.kind === 'day_summary'}
              <DayCard data={it.data} />
            {:else if it.data?.kind === 'cost_report'}
              <CostCard data={it.data} />
            {:else if it.data?.kind === 'av_files'}
              <AvFilesCard files={it.data.files} />
            {:else if it.data?.kind === 'bg_job'}
              {#if it.data.job.mark}
                <Widget initial={it.data.job}/>
              {:else if $jobFeed.masked}
                <span>{t('job.private')}</span>
              {:else}
                <BgJobCard job={it.data.job} />
              {/if}
            {:else if it.data?.kind === 'ffmpeg_missing'}
              <FfmpegCard />
            {:else if it.data?.kind === 'research_report'}
              <ResearchCard data={it.data} />
            {/if}
          {:else if it.kind === 'timing'}
            {#if it.done && it.timings}
              <div class="tim">
                {#if it.timings.stt !== undefined}<span>{t('chat.time_stt', { value: formatSeconds(it.timings.stt) })}</span>{/if}
                {#if it.timings.llm !== undefined}<span>{t('chat.time_llm', { value: formatSeconds(it.timings.llm) })}</span>{/if}
                {#if it.timings.tts !== undefined}<span>{t('chat.time_tts', { value: formatSeconds(it.timings.tts) })}</span>{/if}
              </div>
            {/if}
          {:else if it.kind === 'reminder'}
            <div class="rem" class:game={it.companion}><Icon name={it.companion ? 'game' : 'bell'} size={15} /><span>{it.text}</span></div>
          {:else}
            <div class="err"><Icon name="alert" size={14} /><span>{it.text}</span></div>
          {/if}
        {/each}
      </div>
    </div>

    {#if task && (task.steps.length || !task.finished || task.order?.phase === 'stopped')}
      <TaskPanel {task} {onstop} onhide={ontaskhide} />
    {/if}
    {#if pending}
      <ConfirmCard {pending} {onanswer} compact />
    {/if}
    {#if !pending&&onreport&&windowed}<ReportProof go={onreport}/>{/if}
    {#if !pending}<MicLesson />{/if}
    {#if $jobFeed.ready&&!$jobFeed.masked}<VoiceNoteCard />{/if}
    {#if selection}
      {#key selection.id}
        <SelectionCard {selection} {busy} onaction={onselection} onpaste={onselectionpaste} onclose={onselectionclose} />
      {/key}
    {/if}
    {#if screenAsk}
      <ScreenAskCard ask={screenAsk} {busy} {mic} listening={status === 'listening'} onclose={onscreenaskclose} />
    {/if}

    {#if conversations}
      <Conversations
        {onswitched}
        onclose={() => {
          conversations = false;
          input?.focus();
        }}
      />
    {/if}

    {#if refused.length > 0 || files.length > 0 || pictureHint}
      <div class="files">
        {#each refused as line, i (i)}
          <div class="refused" role="alert"><Icon name="alert" size={13} /><span>{line}</span></div>
        {/each}
        {#if files.length > 0}
          <div class="chips">
            {#each files as f (f.id)}
              <span class="att" title={f.name}>
                <Icon name={f.kind === 'image' ? 'image' : 'file'} size={13} />
                <span class="nm">{f.name}</span>
                {#if f.cut}<em title={t('chat.attach_cut_title')}>{t('chat.attach_cut')}</em>{/if}
                <button class="rm" title={t('chat.attach_remove', { name: f.name })} aria-label={t('chat.attach_remove', { name: f.name })} onclick={() => removeFile(f.id)}>
                  <Icon name="x" size={11} />
                </button>
              </span>
            {/each}
          </div>
        {/if}
        {#if pictureHint}
          <div class="hint"><Icon name="shield" size={12} /><span>{t('chat.attach_hint')}</span></div>
        {/if}
      </div>
    {/if}

    {#if dropping}
      <div class="drop" aria-hidden="true"><Icon name="clip" size={22} /><span>{t('chat.attach_drop')}</span></div>
    {/if}

    <div class="comp">
      <textarea
        bind:this={input}
        bind:value={draft}
        onkeydown={onkey}
        onpaste={onpaste}
        rows="1"
        placeholder={t('chat.placeholder')}
        aria-label={t('chat.message')}
      ></textarea>
      <button class="ib clip" disabled={reading > 0} title={reading > 0 ? t('chat.attach_reading') : t('chat.attach_title')} aria-label={t('chat.attach')} onclick={pick}>
        {#if reading > 0}<span class="orb"></span>{:else}<Icon name="clip" />{/if}
      </button>
      <button
        class="ib"
        class:rec={status === 'listening'}
        disabled={!mic}
        title={t(!mic ? 'chat.voice_off' : status === 'listening' ? 'chat.voice_stop' : 'chat.voice_input')}
        aria-label={t(status === 'listening' ? 'chat.voice_stop' : 'chat.voice_input')}
        aria-pressed={status === 'listening'}
        onclick={onlisten}
      >
        <Icon name="mic" />
      </button>
      {#if busy && !draft.trim() && files.length === 0}
        <button class="ib stop" onclick={onstop} title={t('chat.stop')} aria-label={t('chat.stop')}><Icon name="stop" /></button>
      {:else}
        <button class="ib on" onclick={submit} disabled={!draft.trim() && files.length === 0} title={t('chat.send_title')} aria-label={t('chat.send')}>
          <Icon name="up" />
        </button>
      {/if}
    </div>
  </div>
</div>

<style>
  .chat {
    display: grid;
    grid-template-columns: 1fr;
    width: 100%;
    height: 100%;
    text-align: left;
  }
  .chat.wide {
    grid-template-columns: var(--avatar-column) 1fr;
  }

  /* ---- avatar column ---- */
  .stagecol {
    position: relative;
    overflow: clip;
    border-right: 1px solid var(--line);
    background: linear-gradient(180deg, var(--deep-a), var(--deep-b));
  }
  .girlbox {
    position: absolute;
    left: 50%;
    bottom: 40px;
    width: 270px;
    translate: -50% 0;
  }
  .girlbox:has(:global(.mview.whole)) {width: 70%;}
  .girlbox:has(:global(canvas[data-mika-figure])) {
    /* Reserve horizontal reach including fingertips on both sides. */
    width: min(74%, 246px);
  }
  .plate {
    position: absolute;
    left: 14px;
    right: 14px;
    bottom: 14px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 9px 12px;
    border-radius: 14px;
    background: var(--veil);
    backdrop-filter: blur(14px);
    border: 1px solid var(--line);
    font-size: 13px;
  }
  .plate b {
    font-weight: 800;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .plate span {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--mute);
    font-size: 12px;
    white-space: nowrap;
  }
  .live {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--ok);
    box-shadow: 0 0 10px var(--ok);
  }
  .live.paused {
    background: var(--warn);
    box-shadow: 0 0 10px var(--warn);
  }
  .live.busy {
    background: var(--c);
    box-shadow: 0 0 10px var(--c);
  }

  /* ---- chat column ---- */
  .chatcol {
    container: dialogue / inline-size;
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .auto-access {
    display: flex;
    gap: 7px;
    align-items: center;
    justify-content: center;
    padding: 6px 12px;
    flex: none;
    font-size: 12px;
    font-weight: 700;
    color: var(--warn);
    background: color-mix(in srgb, var(--warn) 8%, transparent);
    border: none;
    cursor: pointer;
  }
  .auto-access:hover { background: color-mix(in srgb, var(--warn) 14%, transparent); }
  .cbar {
    height: 54px;
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 14px;
    border-bottom: 1px solid var(--line);
  }
  @container dialogue (max-width: 586px) {
    .cbar { gap: 4px; padding-inline: 8px; }
    .cbar .tg { width: 30px; justify-content: center; padding: 0; }
    .cbar .tg span { display: none; }
  }
  @container dialogue (max-width: 390px) {
    .cbar { gap: 3px; padding-inline: 6px; }
    .cbar > span:first-child { display: none; }
  }
  .grow {
    flex: 1;
  }
  .setup {
    margin: 10px 14px 0;
    padding: 10px 10px 10px 14px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    border-radius: 16px;
    border: 1px solid rgba(var(--v-rgb), 0.35);
    background: rgba(var(--v-rgb), 0.1);
    font-size: 13px;
  }
  /* A calm line, not an alarm: the app works, it only tells where to look. */
  .crash {
    flex: none;
    margin: 10px 14px 0;
    padding: 8px 8px 8px 14px;
    display: flex;
    align-items: center;
    gap: 6px 12px;
    border-radius: 14px;
    border: 1px solid var(--line2);
    background: rgba(255, 255, 255, 0.04);
    font-size: 12.5px;
    color: var(--mute);
  }
  .crash span {
    flex: 1;
    min-width: 0;
  }
  .crash .link {
    all: unset;
    flex: none;
    cursor: pointer;
    font-weight: 700;
    color: var(--v);
    white-space: nowrap;
  }
  .crash .link:hover {
    text-decoration: underline;
  }
  .crash .link:focus-visible {
    outline: 2px solid rgba(var(--v-rgb), 0.7);
    outline-offset: 2px;
  }
  .crash .ib {
    width: 24px;
    height: 24px;
  }
  .msgs {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 16px;
    display: flex;
    -webkit-mask: linear-gradient(transparent, #000 18px);
    mask: linear-gradient(transparent, #000 18px);
  }
  /* Messages stick to the bottom while the list is short. */
  .flow {
    margin-top: auto;
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 14px 0 12px;
  }
  .flow:has(> .empty) {
    margin-bottom: auto;
  }
  .empty {
    margin: 0 auto;
    color: var(--dim);
    text-align: center;
  }
  .bub {
    max-width: 80%;
    padding: 9px 14px;
    border-radius: 18px;
    font-size: 14px;
    line-height: 1.4;
    white-space: pre-wrap;
    word-break: break-word;
    user-select: text;
  }
  .bub.u {
    align-self: flex-end;
    color: var(--on-v);
    background: linear-gradient(135deg, var(--v), var(--v-deep));
    border-bottom-right-radius: 6px;
    font-weight: 500;
  }
  .bub.a {
    align-self: flex-start;
    background: rgba(255, 255, 255, 0.06);
    border: 1px solid var(--line);
    border-bottom-left-radius: 6px;
    font-weight: 400;
  }
  .bub.a code {
    font-family: var(--mono);
    font-size: 0.92em;
    padding: 1px 5px;
    border-radius: 5px;
    background: rgba(255, 255, 255, 0.08);
  }
  .bub.a.pending::after {
    content: '▍';
    color: var(--v);
    animation: blink 1s steps(2) infinite;
  }
  @keyframes blink {
    50% {
      opacity: 0;
    }
  }
  /* The offer to save the last steps as a skill, under the reply. */
  .offer {
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-top: -2px;
    padding: 5px 11px;
    border-radius: 999px;
    border: 1px solid rgba(var(--v-rgb), 0.35);
    background: rgba(var(--v-rgb), 0.1);
    color: var(--v);
    font: inherit;
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
  }
  .offer:hover {
    background: rgba(var(--v-rgb), 0.18);
  }
  .offer:focus-visible {
    outline: 2px solid rgba(var(--v-rgb), 0.7);
    outline-offset: 2px;
  }
  .stp {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 11.5px;
    color: var(--mute);
    font-weight: 600;
  }
  .stp :global(.icon) {
    color: var(--ok);
  }
  .stp.fail :global(.icon) {
    color: var(--bad);
  }
  .stp .what {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .stp .ms {
    flex: none;
    font-variant-numeric: tabular-nums;
  }
  .orb {
    flex: none;
    width: 11px;
    height: 11px;
    box-sizing: border-box;
    border-radius: 50%;
    border: 2px solid rgba(255, 255, 255, 0.15);
    border-top-color: var(--c);
    animation: rot 0.8s linear infinite;
  }
  @keyframes rot {
    to {
      rotate: 360deg;
    }
  }
  .vol {
    flex: none;
    width: 90px;
    height: 4px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.12);
    overflow: hidden;
  }
  .vol i {
    display: block;
    height: 100%;
    border-radius: 2px;
    background: linear-gradient(90deg, var(--v), var(--p));
  }
  .prog {
    flex: none;
    width: 70px;
    height: 3px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.12);
    overflow: hidden;
  }
  .prog i {
    display: block;
    height: 100%;
    border-radius: 2px;
    background: linear-gradient(90deg, var(--v), var(--c));
    transition: width 0.3s;
  }
  .err {
    display: flex;
    gap: 8px;
    align-items: flex-start;
    padding: 9px 12px;
    border-radius: 14px;
    font-size: 13px;
    color: var(--bad-ink);
    background: rgba(255, 107, 125, 0.1);
    border: 1px solid rgba(255, 107, 125, 0.3);
    user-select: text;
  }
  .err :global(.icon) {
    color: var(--bad);
    margin-top: 2px;
  }
  .tim {
    display: flex;
    gap: 12px;
    margin: -3px 0 0 4px;
    font-size: 11px;
    color: var(--dim);
    font-variant-numeric: tabular-nums;
  }
  .rem {
    align-self: flex-start;
    max-width: 80%;
    display: flex;
    gap: 9px;
    align-items: flex-start;
    padding: 9px 14px;
    border-radius: 16px;
    font-size: 14px;
    line-height: 1.4;
    /* The end of focus lists what came, one line each. */
    white-space: pre-wrap;
    word-break: break-word;
    background: rgba(var(--c-rgb), 0.08);
    border: 1px solid rgba(var(--c-rgb), 0.3);
    user-select: text;
  }
  .rem :global(.icon) {
    flex: none;
    color: var(--c);
    margin-top: 2px;
  }
  /* A line of the companion in games (decision 0054): her own colour, not a notice. */
  .rem.game {
    background: rgba(var(--p-rgb), 0.08);
    border-color: rgba(var(--p-rgb), 0.3);
  }
  .rem.game :global(.icon) {
    color: var(--p);
  }
  .comp {
    flex: none;
    margin: 0 14px 14px;
    min-height: 46px;
    box-sizing: border-box;
    border-radius: 23px;
    display: flex;
    align-items: flex-end;
    gap: 8px;
    padding: 5px 6px 5px 18px;
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid var(--line2);
  }
  .comp:focus-within {
    border-color: rgba(var(--v-rgb), 0.55);
  }
  textarea {
    flex: 1;
    min-width: 0;
    align-self: center;
    border: 0;
    outline: 0;
    resize: none;
    background: transparent;
    font-size: 14px;
    line-height: 1.5;
    padding: 0;
    user-select: text;
  }
  textarea::placeholder {
    color: var(--dim);
  }
  .comp .ib {
    width: 34px;
    height: 34px;
  }
  .ib.rec {
    color: #fff;
    border-color: transparent;
    background: linear-gradient(135deg, var(--v), var(--p));
    animation: rec 1.1s ease-in-out infinite;
  }
  @keyframes rec {
    50% {
      box-shadow: 0 0 0 5px rgba(var(--v-rgb), 0.22);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .ib.rec {
      animation: none;
    }
  }
  .ib.stop {
    color: var(--bad);
    border-color: rgba(255, 107, 125, 0.4);
    background: rgba(255, 107, 125, 0.12);
  }

  /* ---- attachments (decision 0053) ---- */
  .uatt {
    align-self: flex-end;
    max-width: 80%;
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 6px;
    margin-top: -3px;
  }
  .att {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    max-width: 220px;
    padding: 4px 10px;
    border-radius: 999px;
    border: 1px solid rgba(var(--v-rgb), 0.35);
    background: rgba(var(--v-rgb), 0.1);
    font-size: 12px;
    font-weight: 600;
  }
  .att :global(.icon) {
    color: var(--v);
  }
  .att .nm {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .att em {
    flex: none;
    font-style: normal;
    font-weight: 700;
    font-size: 11px;
    color: var(--mute);
  }
  .files {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 0 14px 8px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chips .att {
    padding-right: 4px;
  }
  .rm {
    all: unset;
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    cursor: pointer;
    color: var(--mute);
  }
  .rm:hover {
    color: var(--ink);
    background: rgba(255, 255, 255, 0.1);
  }
  .rm:focus-visible {
    outline: 2px solid rgba(var(--v-rgb), 0.7);
  }
  .refused {
    display: flex;
    gap: 7px;
    align-items: flex-start;
    font-size: 12px;
    color: var(--bad-ink);
  }
  .refused :global(.icon) {
    color: var(--bad);
    margin-top: 1px;
  }
  .hint {
    display: flex;
    gap: 6px;
    align-items: center;
    font-size: 11.5px;
    color: var(--mute);
  }
  .drop {
    position: absolute;
    inset: 62px 10px 10px;
    z-index: 5;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    border-radius: 20px;
    border: 2px dashed rgba(var(--v-rgb), 0.7);
    background: var(--veil);
    backdrop-filter: blur(6px);
    color: var(--v);
    font-weight: 700;
    pointer-events: none;
  }
  .ib.clip .orb {
    width: 14px;
    height: 14px;
  }
</style>

<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { onMount, tick } from 'svelte';
  import { listen } from '@tauri-apps/api/event';
  import Icon from './Icon.svelte';
  import { isMessageKey, t } from './i18n';
  import type { ConfirmationMode } from './confirm';
  import { ruleLabel } from './rules';


  interface Rule {
    id: number;
    tool: string;
    pattern: string;
    decision: 'allow' | 'deny';
    created_at: string;
  }
  interface AuditEntry {
    at: string;
    tool: string;
    target: string;
    risk: string;
    decision: string;
    decided_by: string;
  }

  interface InboxSource {
    provider: 'telegram' | 'outlook';
    task_id: number;
    serial: number;
  }

  let inbox = $state<InboxSource[] | null>(null);
  let withdrawing = $state<number | null>(null);
  let inboxRevision = 0;
  async function refreshInbox() {
    const stamp = ++inboxRevision;
    try {
      const sources = await invoke<InboxSource[]>('inbox_sources');
      if (stamp === inboxRevision) inbox = sources;
    } catch (e) {
      if (stamp === inboxRevision) {
        inbox = null;
        error = String(e);
      }
    }
  }

  async function withdraw(source: InboxSource) {
    if (withdrawing !== null) return;
    withdrawing = source.serial;
    ++inboxRevision;
    error = '';
    try {
      await invoke('revoke_inbox_source', { taskId: source.task_id, serial: source.serial });
    } catch (e) {
      error = String(e);
    } finally {
      await refreshInbox();
      withdrawing = null;
    }
  }

  interface CloudView {
    blocked: boolean;
    mode: ConfirmationMode;
    trusted: { chat: string; speech: string | null } | null;
    declined: number;
    grants: { provider: string; source: string; kind: 'text' | 'image' | 'audio' }[];
  }
  let cloud = $state<CloudView | null>(null);
  let changing = $state(false);
  let reviewAll = $state(false);
  let modeChoice = $state<HTMLButtonElement>();
  let warning = $state<HTMLDivElement>();
  const automatic = $derived(cloud?.mode === 'allow_all');
  let revision = 0;

  async function review(enabled: boolean) {
    reviewAll = enabled && !automatic;
    await tick();
    if (reviewAll) {
      warning?.scrollIntoView({ block: 'nearest' });
    } else {
      modeChoice?.focus({ preventScroll: true });
      modeChoice?.scrollIntoView({ block: 'nearest' });
    }
  }

  async function refreshCloud() {
    const stamp = ++revision;
    try {
      const value = await invoke<CloudView>('cloud_status');
      if (revision === stamp) cloud = value;
    } catch (e) {
      error = String(e);
    }
  }

  async function changeAccess(command: 'set_cloud_access' | 'set_confirmation_mode', args: Record<string, boolean | ConfirmationMode>) {
    if (changing) return;
    changing = true;
    error = '';
    ++revision;
    try {
      cloud = await invoke<CloudView>(command, args);
      reviewAll = false;
    } catch (e) {
      error = String(e);
    } finally {
      changing = false;
    }
  }

  const setCloud = (ask: boolean) => changeAccess('set_cloud_access', { ask });
  function setMode(mode: ConfirmationMode) {
    if (changing) return;
    if (mode === 'allow_all' && !automatic && !reviewAll) {
      reviewAll = true;
      return;
    }
    if (mode === cloud?.mode) {
      reviewAll = false;
      return;
    }
    void changeAccess('set_confirmation_mode', { mode, acknowledged: mode === 'allow_all' && reviewAll });
  }

  let rules = $state<Rule[]>([]);
  let audit = $state<AuditEntry[]>([]);
  let error = $state('');

  async function load() {
    try {
      rules = await invoke<Rule[]>('list_rules');
      audit = await invoke<AuditEntry[]>('recent_audit', { limit: 30 });
    } catch (e) {
      error = String(e);
    }
  }

  // "Ask" removes the rule: without a rule the assistant asks every time.
  async function ask(id: number) {
    try {
      await invoke('remove_rule', { id });
    } catch (e) {
      error = String(e);
    }
    await load();
  }

  const time = (s: string) => s.replace('T', ' ').slice(0, 16);
  /** Text for a code from the backend, or the code itself when it is new. */
  const label = (prefix: string, code: string) => {
    const key = `${prefix}.${code}`;
    return isMessageKey(key) ? t(key) : code;
  };

  onMount(() => {
    void load();
    void refreshCloud();
    void refreshInbox();
    const handler = listen<{ type: string }>('mika://event', (e) => {
      if (e.payload.type === 'confirm_resolved') void refreshCloud();
      if (e.payload.type === 'order_updated') void refreshInbox();
    });
    return () => { void handler.then((off) => off()); };
  });
</script>

{#if cloud}
  <section class="prompt-mode" class:automatic data-prompt-mode>
    <header>
      <strong>{t('permissions.frequency')}</strong>
      <div class="seg" role="group" aria-label={t('permissions.frequency')}>
        <button class:on={cloud.mode === 'minimum'} aria-pressed={cloud.mode === 'minimum'} disabled={changing}
          onclick={() => setMode('minimum')}>{t('permissions.fewer')}</button>
        <button class:on={cloud.mode === 'step_by_step'} aria-pressed={cloud.mode === 'step_by_step'} disabled={changing}
          onclick={() => setMode('step_by_step')}>{t('permissions.each')}</button>
        <button class="all" bind:this={modeChoice} class:on={automatic} aria-pressed={automatic} disabled={changing}
          aria-expanded={reviewAll}
          onclick={() => review(!reviewAll)}>{t('permissions.all')}</button>
      </div>
    </header>
    {#if reviewAll || automatic}
      <div class="warning" bind:this={warning} role="status" data-mode-warning>
        <strong><Icon name="shield" size={16} />{t(automatic ? 'permissions.active_all' : 'permissions.all_title')}</strong>
        <p>{t('permissions.all_hint')}</p>
        <div class="mode-limit">{t('permissions.all_limits')}</div>
        {#if reviewAll}
          <div class="choices">
            <button class="bt" disabled={changing} onclick={() => review(false)}>{t('permissions.cancel_all')}</button>
            <button class="bt enable" disabled={changing} onclick={() => setMode('allow_all')}>{t('permissions.enable_all')}</button>
          </div>
        {/if}
      </div>
    {:else}
      <p>{t(cloud.mode === 'minimum' ? 'permissions.fewer_hint' : 'permissions.each_hint')}</p>
      <div class="mode-limit">{t('permissions.protected')}</div>
    {/if}
    <div class="mode-note">{t('permissions.change')}</div>
    {#if error}<p class="err" role="alert">{error}</p>{/if}
  </section>
  <section class="cloud-access">
    <header>
      <Icon name="shield" />
      <strong>{t('permissions.cloud')}</strong>
    </header>
    {#if cloud.trusted}
      <div class="grant" data-trusted>
        <div>
          <strong>{t('permissions.trusted')}</strong>
          <p>{t('permissions.trustedHint')}</p>
          <bdi>{cloud.trusted.chat}</bdi>
          {#if cloud.trusted.speech}<small>{cloud.trusted.speech}</small>{/if}
        </div>
      </div>
    {/if}
    {#if !cloud.trusted || cloud.grants.length > 0}
      <p>{t(cloud.blocked ? 'permissions.blocked_hint' : automatic ? 'permissions.all_transfers' : 'permissions.limit')}</p>
    {/if}
    {#each cloud.grants as grant}
      <div class="grant">
        <span>{t(`permissions.${grant.kind}`)}</span>
        <div>
          <bdi>{grant.source}</bdi>
          <small>{grant.provider}</small>
        </div>
      </div>
    {/each}
    <div class="choices">
      {#if cloud.grants.length === 0 && !cloud.trusted && (!automatic || cloud.blocked)}
        <span>{t(cloud.blocked ? 'permissions.blocked' : 'permissions.empty')}</span>
      {/if}
      {#if cloud.declined > 0}
        <span>{t('permissions.rejected', { count: cloud.declined })}</span>
      {/if}
      {#if !cloud.blocked}
        <button class="bt" disabled={changing} onclick={() => setCloud(false)}>
          {t(cloud.grants.length || cloud.trusted ? 'permissions.revoke' : 'permissions.block')}
        </button>
      {/if}
      {#if cloud.blocked || cloud.declined > 0 || cloud.trusted}
        <button class="bt" disabled={changing} onclick={() => setCloud(true)}>
          {t(cloud.blocked ? (automatic ? 'permissions.resume_all' : 'permissions.reset') : cloud.trusted ? 'permissions.forget' : 'permissions.reset_all')}
        </button>
      {/if}
    </div>
  </section>
{/if}

{#if inbox}
  <section class="inbox-access">
    <header>
      <Icon name="shield" />
      <strong>{t('permissions.inbox')}</strong>
    </header>
    <p>{t('permissions.inbox_hint')}</p>
    {#each inbox as source (source.serial)}
      <div class="grant">
        <span>{source.provider === 'telegram' ? 'Telegram' : 'Outlook'}</span>
        <div>{t('permissions.inbox_task', { task: source.task_id, source: source.serial })}</div>
        <button class="bt" disabled={withdrawing !== null} onclick={() => withdraw(source)}>
          {t('permissions.revoke')}
        </button>
      </div>
    {:else}
      <div class="empty">{t('permissions.inbox_empty')}</div>
    {/each}
  </section>
{/if}

<div class="lbl">{t('permissions.rules')}</div>
{#if rules.length === 0}
  <p class="empty">{t('permissions.none')}</p>
{:else}
  {#each rules as r (r.id)}
    <div class="perm">
      <span class="tool">{r.tool}</span>
      {#if ruleLabel(r.pattern)}
        <span class="named" title={r.pattern}>{t(ruleLabel(r.pattern)!)}</span>
      {:else}
        <code title={r.pattern}>{r.pattern}</code>
      {/if}
      <div class="seg">
        {#if r.decision === 'allow'}
          <button class="on">{t('permissions.always')}</button>
          <button onclick={() => ask(r.id)}>{t('permissions.ask')}</button>
        {:else}
          <button onclick={() => ask(r.id)}>{t('permissions.ask')}</button>
          <button class="on">{t('permissions.deny')}</button>
        {/if}
      </div>
    </div>
  {/each}
{/if}

<div class="lbl">{t('permissions.log')}</div>
{#if audit.length === 0}
  <p class="empty">{t('permissions.log_empty')}</p>
{:else}
  <ul>
    {#each audit as a, i (i)}
      <li>
        <span class="at">{time(a.at)}</span>
        <span class="rk {a.risk}">{label('risk', a.risk)}</span>
        <span class="tool">{a.tool}</span>
        <code title={a.target}>{a.target}</code>
        <span class="d {a.decision}">{label('decision', a.decision)}</span>
        <span class="by">{label('by', a.decided_by)}</span>
      </li>
    {/each}
  </ul>
{/if}
{#if error && !cloud}<p class="err">{error}</p>{/if}

<style>
  .inbox-access .grant { flex-wrap: wrap; }
  .inbox-access .grant div { flex: 1 1 115px; }
  .cloud-access, .inbox-access, .prompt-mode {
    padding: 16px;
    margin-bottom: 16px;
    border: 1px solid rgba(var(--v-rgb), 0.24);
    border-radius: 16px;
    background: linear-gradient(120deg, rgba(var(--v-rgb), 0.10), transparent);
    color: var(--ink);
    font-size: 13px;
    text-align: left;
  }
  .prompt-mode header { flex-wrap: wrap; justify-content: space-between; }
  .prompt-mode p { margin: 12px 0 6px; line-height: 1.5; }
  .prompt-mode .seg { margin: 0; flex-wrap: wrap; }
  .mode-limit { color: var(--ink2); line-height: 1.5; }
  .mode-note { color: var(--mute); margin-top: 10px; line-height: 1.5; font-size: 12px; }
  .prompt-mode .seg { max-width: 100%; }
  .prompt-mode .all.on, .enable { background: color-mix(in srgb, var(--warn) 14%, var(--island)); color: var(--warn); }
  .enable, .prompt-mode.automatic { border-color: color-mix(in srgb, var(--warn) 48%, transparent); }
  .warning { margin-top: 15px; scroll-margin-block: 12px; }
  .warning strong { display: flex; gap: 7px; align-items: center; color: var(--warn); }
  .warning p { margin-top: 7px; }
  .choices { flex-wrap: wrap; }
  header, .choices, .grant {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  header { color: var(--ink-v); font-size: 14px; }
  .cloud-access p, .inbox-access p { margin: 6px 0 12px; color: var(--ink2); line-height: 1.5; }
  .choices { margin-top: 12px; flex-wrap: wrap; }
  .choices span { color: var(--ink2); margin-right: auto; }
  .grant { padding: 10px 0; border-top: 1px solid var(--line); overflow-wrap: anywhere; }
  .grant span {
    flex-shrink: 0;
    border-radius: 8px;
    padding: 4px 8px;
    color: var(--ink-v);
    background: rgba(var(--v-rgb), 0.18);
  }
  .grant small { display: block; margin-top: 3px; color: var(--mute); user-select: text; }
  .empty {
    margin: 0;
    color: var(--mute);
    font-size: 13px;
  }
  .perm {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 0;
    border-top: 1px solid var(--line);
    font-size: 14px;
  }
  .perm:first-child {
    border-top: 0;
    padding-top: 0;
  }
  .perm .seg {
    margin-left: auto;
    flex: none;
    padding: 3px;
  }
  .perm .seg button {
    padding: 5px 10px;
    font-size: 12px;
  }
  .perm .seg button.on {
    cursor: default;
  }
  .tool {
    flex: none;
    font-weight: 700;
    font-size: 13px;
  }
  .named {
    min-width: 0;
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 13px;
  }
  code {
    min-width: 0;
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font: 12px var(--mono);
    color: var(--ink-v);
    user-select: text;
  }
  .lbl {
    margin-top: 22px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border-radius: 12px;
    border: 1px solid var(--line);
    background: rgba(255, 255, 255, 0.03);
    font-size: 12px;
  }
  .at {
    flex: none;
    color: var(--dim);
    font-variant-numeric: tabular-nums;
  }
  .d {
    flex: none;
    font-weight: 700;
    color: var(--ok);
  }
  .d.deny,
  .d.timeout {
    color: var(--bad);
  }
  .by {
    flex: none;
    color: var(--dim);
  }
  @container (max-width: 670px) {
    .perm, li {
      display: grid;
      grid-template-columns: minmax(0, 1fr) auto;
      gap: 5px 12px;
    }
    .perm .seg { grid-area: 1 / 2 / 3 / 3; }
    .perm .tool, li .tool, .d { overflow-wrap: anywhere; }
    .perm .named, .perm code, li code {
      white-space: normal;
      overflow-wrap: anywhere;
    }
    li .tool, li code { grid-column: 1 / -1; }
    li .rk, li .by { justify-self: end; }
    .inbox-access .grant { flex-wrap: wrap; }
  }
  .err {
    margin: 10px 0 0;
    font-size: 12.5px;
    color: var(--bad);
  }
</style>

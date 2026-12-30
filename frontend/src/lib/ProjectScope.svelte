<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { t } from './i18n';
  import { rememberProject, forgetProject, forgetProjectJob, pickProject, watchProjectPage } from './code/session';
  import CodeBrief from './code/CodeBrief.svelte';
  import CodeDraft from './code/CodeDraft.svelte';
  import type { Brief } from './code/sketch';
  import CodeChecks from './code/CodeChecks.svelte';
  import { languages, type Language } from './code/evidence';
  import Icon from './Icon.svelte';
  import { changed, displayName, encoding, label, type Preview, type Report } from './projectView';
  import EditorPanel from './codeIde/EditorPanel.svelte';

  let ideOpen = $state(false);
  let report = $state.raw<Report | null>(null);
  let mode = $state<'files' | 'edits' | 'skips' | 'checks' | 'draft'>('files');
  let creating = $state(false);
  let lesson = $state<Language>('rust');
  let example = $state<Language | null>(null);
  let exclude = $state(false);
  let root = $state(0);
  let scopeOpen = $state(false);
  let query = $state('');
  let focus = $state<number | null>(null);
  let active = $state<number | null>(null);
  let pending = $state(false);
  let closing = $state(false);
  let resuming = false;
  let notice = $state('');
  let detail = $state('');
  let preview = $state.raw<Preview | null>(null);
  const sources = $derived(report?.files.filter((f) => f.root === root) ?? []);
  const hasPanel = $derived(sources.some(f=>f.path==='mika-panel.json'));
  const changes = $derived(sources.filter(changed));
  const repo = $derived(report?.git[root]);
  const skips = $derived(report?.skips.filter((s) => s.root === root || s.root === null) ?? []);
  const filter = $derived(query.toLowerCase().trim());
  const visible = $derived((mode === 'edits' ? changes : sources).filter(f => f.path.toLowerCase().includes(filter)));
  const removed = $derived(mode === 'edits' ? repo?.deleted.filter(f => f.path.toLowerCase().includes(filter)) ?? [] : []);
  const current = $derived(visible.find(f => f.id === focus) ?? visible[0]);
  const section = $derived([
    { id: 'files', count: sources.length }, { id: 'edits', count: changes.length + (repo?.deleted.length ?? 0) },
    { id: 'skips', count: report?.roots.length === 1 ? report.skip_count : skips.length }
  ] as const);

  function remember() {
    if (active !== null && report) rememberProject({
      key:active, task:report.task_id, epoch:report.epoch, root, focus, mode, example
    });
  }
  function reset() {
    if(active !== null) forgetProject(active);
    active = null;
    report = null;
    pending = false;
    preview = null;
    focus = null;
    detail = '';
    scopeOpen = false;
    ideOpen = false;
    query = '';
    root = 0;
    mode = 'files';
    example = null;
  }
  function lost(key: number) {
    if (key !== active) return;
    reset();
    notice = t('project.revoked');
    void invoke('close_project', { key }).catch((e) => {
      if (active === null && !closing) notice = label(String(e));
    });
  }
  async function open(language: Language | null = null, brief?:Brief, review=false) {
    if (active !== null || closing) return;
    notice = '';
    const key = Date.now();
    active = key;
    pending = true;
    try {
      const view = brief
        ? await invoke<Report | null>('project_draft', { key, brief })
        : language
        ? await invoke<Report | null>('project_exercise', { key, language, review })
        : await invoke<Report | null>('review_project', { key, exclude });
      if (active !== key) {
        if (view) await invoke('close_project', { key });
        return;
      }
      if (!view) { reset(); return; }
      if (!await invoke<boolean>('project_is_open', { key })) { lost(key); return; }
      if (active === key) {
        report = view;
        example = language;
        if (brief) { creating=false; mode='draft'; }
        else if (language) mode = 'checks';
        remember();
      }
    } catch (error) {
      if (key === active) { reset(); notice = label(String(error)); }
    } finally {
      if (key === active) pending = false;
    }
  }
  async function close() {
    const key = active;
    if (key === null) return;
    reset();
    closing = true;
    try {
      await invoke('close_project', { key });
    } catch (error) {
      notice = label(String(error));
    } finally {
      closing = false;
    }
  }
  onMount(() => watchProjectPage((nextRoot) => {
    if (active===null || !report?.roots[nextRoot]) return;
    root=nextRoot;
    scopeOpen=false;
    ideOpen=false;
    query='';
    focus=null;
    mode='checks';
  }));
  onMount(() => {
    const saved=pickProject();
    if (!saved) return;
    active=saved.key;
    resuming=true;
    pending=true;
    void (async () => {
      try {
        const view=await invoke<Report>('project_checks',{key:saved.key,request:{action:'resume'}});
        if(active!==saved.key) return;
        if(view.task_id!==saved.task || view.epoch!==saved.epoch ||
            !await invoke<boolean>('project_is_open',{key:saved.key})) {lost(saved.key);return;}
        if(active!==saved.key) return;
        root=view.roots[saved.root] ? saved.root : 0;
        focus=saved.focus;
        mode=saved.mode;
        example=saved.example;
        report=view;
      } catch { lost(saved.key); }
      finally {
        if(active===saved.key) pending=false;
        resuming=false;
      }
    })();
  });
  onDestroy(() => {
    if(report || resuming) {
      remember();
      active=null;
    } else void close();
  });

  $effect(() => {
    const key = active;
    if (key === null || !report) return;
    let running = false;
    const timer = setInterval(async () => {
      if (running) return;
      running = true;
      try {
        if (!await invoke<boolean>('project_is_open', { key })) lost(key);
      } catch { lost(key); }
      finally { running = false; }
    }, 500);
    return () => clearInterval(timer);
  });

  $effect(() => {
    const file = current?.id;
    const key = active;
    let stale = false;
    preview = null;
    detail = '';
    if (file === undefined || key === null || mode === 'skips' || mode === 'checks' || mode === 'draft' || scopeOpen || ideOpen) return;
    void (async () => {
      try {
        const data = await invoke<Preview>('project_excerpt', { key, file });
        if (stale) return;
        if (!await invoke<boolean>('project_is_open', { key })) lost(key);
        else if (!stale && active === key) preview = data;
      } catch (error) {
        if (stale) return;
        if (String(error) === 'revoked') lost(key);
        else detail = label(String(error));
      }
    })();
    return () => { stale = true; };
  });
</script>

<div class="project-scope">
  {#if !report}
    {#if creating}
      <CodeBrief {pending} submit={(brief)=>open(null, brief)}
        cancel={()=>{creating=false;notice='';void close();}}/>
    {:else}
    <div class="start">
      <div class="illustration" aria-hidden="true">
        <svg width="122" height="78" viewBox="0 0 168 108" fill="none">
          <rect x="23" y="10" width="120" height="71" rx="10" transform="rotate(-6 83 46)" fill="var(--panel)" stroke="currentColor" opacity=".45" />
          <rect x="31" y="17" width="117" height="76" rx="11" fill="var(--panel)" stroke="currentColor" stroke-width="1.6" />
          <path d="M31 37h117" stroke="currentColor" opacity=".35" />
          {#each [43,50,57] as x}<circle cx={x} cy="27" r="1.8" fill="currentColor" />{/each}
          <g stroke="currentColor" stroke-width="2.7" stroke-linecap="round" stroke-linejoin="round">
            <path d="m63 55-10 9 10 9m25-18 10 9-10 9M80 50l-9 28"/>
            <path d="M109 52h22m-22 9h16m-16 9h9" opacity=".4" />
          </g>
          <path d="M137 68l15 5v12c0 9-9 15-15 17-6-2-15-8-15-17V73z" fill="var(--panel)" stroke="var(--ok)" stroke-width="1.7"/>
          <path d="m130 85 5 5 9-10" stroke="var(--ok)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      </div>
      <h4>{pending ? t('project.working') : closing ? t('project.stopping') : t('project.intro')}</h4>
      <p>{pending ? t('project.slow') : t('project.help')}</p>
      {#if pending}
        <button class="bt" onclick={close}><Icon name="stop" />{t('project.stop')}</button>
      {:else}
        <div class="start-actions">
          <button class="bt pri" disabled={closing} onclick={() => open()}><Icon name="folder" />{t('project.choose')}</button>
          <button class="bt" disabled={closing} onclick={() => {creating=true;notice='';}}><Icon name="plus"/>{t('draft.create')}</button>
        </div>
        <label class="exclude"><input type="checkbox" bind:checked={exclude}/>{t('project.restrict')}</label>
      {/if}
    </div>
    {#if !pending}
      <div class="exercise">
        <span class="folder"><Icon name="term" size={19}/></span>
        <div class="context">
          <strong>{t('code.exercise')}</strong>
          <small>{t('code.exercise_hint')}</small>
          {#if lesson==='rust'}
            <button class="review-link" disabled={closing} onclick={()=>open('rust',undefined,true)}>{t('contract.sample')}</button>
          {/if}
        </div>
        <div class="pick">
          <select aria-label={t('code.language')} disabled={closing} bind:value={lesson}>
            {#each Object.entries(languages) as [id,name]}<option value={id}>{name}</option>{/each}
          </select>
          <button class="bt" disabled={closing} onclick={() => open(lesson)}>{t('code.open_example')}</button>
        </div>
      </div>
    {/if}
    {/if}
    <div class="safe"><Icon name="shield" size={14} /> {t('project.safety')}</div>
    {#if notice}<p role="status" class="issue">{notice}</p>{/if}
  {:else if repo}
    <div class="toolbar">
      <span class="folder"><Icon name="folder" size={20}/></span>
      <div class="context">
        {#if report.roots.length > 1}
          <select aria-label={t('project.folder')} bind:value={root} onchange={() => { ideOpen = false; focus = null; query = ''; if(mode==='draft') mode='files'; }}>
            {#each report.roots as path, i}<option value={i}>{path}</option>{/each}
          </select>
        {:else}
          <strong title={report.roots[root]}>{example ? languages[example] + ' · Esc' : displayName(report.roots[root])}</strong>
        {/if}
        <small class="branch" title={label(repo.state)}>{[repo.branch, repo.head?.slice(0,7)].filter(Boolean).join(' · ') || label(repo.state)}</small>
      </div>
      {#if current && mode !== 'skips'}
        <button class="bt scope" aria-expanded={ideOpen} title={t(ideOpen ? 'ide.back' : 'ide.open')}
          aria-label={t(ideOpen ? 'ide.back' : 'ide.open')}
          onclick={() => { scopeOpen = false; ideOpen = !ideOpen; }}><Icon name={ideOpen ? 'back' : 'plug'} /></button>
      {/if}
      <button aria-expanded={scopeOpen} class="bt scope" title={t('project.more')} aria-label={t('project.more')} onclick={() => { ideOpen = false; scopeOpen = !scopeOpen; }}><Icon name="shield" /></button>
      <button class="bt close" onclick={close}><Icon name="x" size={15}/>{t('project.close')}</button>
    </div>
    {#if ideOpen && active !== null && current}
      {#key active + '/' + current.id}
        <EditorPanel session={active} file={current} folder={report.roots[root]}
          updated={next => {
            if (active === null || report?.task_id !== next.task_id || report.epoch !== next.epoch) return;
            forgetProjectJob(active);
            preview = null;
            report = next;
          }} />
      {/key}
    {:else if scopeOpen}
      <div class="access">
        <b>{t('project.task', { id: report.task_id })} · {t('project.local')}</b>
        <p>{t('project.safety')}. {t('project.lifetime')}.</p>
        <small>{t('project.source')}</small>
        {#each report.roots as path}<div><bdi>{path}</bdi></div>{/each}
        {#if report.exclusions.length}
          <small>{t('project.excluded_roots')}</small>
          {#each report.exclusions as path}<div><bdi>{path}</bdi></div>{/each}
        {/if}
        <small>Git</small>
        <div>{label(repo.state)}{#if repo.index_version} · {t('project.index')} {repo.index_version.slice(0, 10)}{/if}</div>
        <small>{t('project.older')}</small>
      </div>
    {:else}
      <div class="tabs">
        {#each section as item}
          <button aria-pressed={mode === item.id} onclick={() => { mode = item.id; query = ''; focus = null; }}>
            {label(item.id)} <span>{item.count}</span>
          </button>
        {/each}
        {#if hasPanel}
          <button aria-pressed={mode==='draft'} onclick={()=>{mode='draft';query='';}}>{t('draft.tab')}</button>
        {:else}
        <button class="checks-tab" aria-pressed={mode === 'checks'} onclick={() => { mode = 'checks'; query = ''; }}>
          <Icon name="term" size={14} />{t('code.checks')}
        </button>
        {/if}
        {#if mode === 'files' || mode === 'edits'}
          <label class="search">
            <Icon name="search" size={14}/>
            <input type="search" placeholder={t('project.search')} aria-label={t('project.search')} bind:value={query} />
          </label>
        {/if}
      </div>
      {#if mode==='draft' && active!==null && hasPanel}
        {#key report}
          {#key root}
            <CodeDraft session={active} {root} {report} {lost}/>
          {/key}
        {/key}
      {:else if mode === 'checks' && active !== null}
        {#key report}
          {#key root}
            <CodeChecks session={active} {report} {root} {example} {lost} />
          {/key}
        {/key}
      {:else if mode === 'skips'}
        <div class="omissions">
          {#each skips as item}
            <div><bdi>{item.path ?? t('project.redacted')}</bdi><span>{label(item.reason)}</span></div>
          {:else}<p>{t('project.no_skips')}</p>{/each}
          {#if report.skip_count > report.skips.length}
            <small>{t('project.shortened',{ shown: report.skips.length, total: report.skip_count })}</small>
          {/if}
        </div>
      {:else}
        <div class="browser">
          <div class="tree">
            {#each visible.slice(0, 200) as f (f.id)}
              <button class:selected={current?.id === f.id} aria-label={f.path} aria-pressed={current?.id === f.id} title={f.path} onclick={() => {focus = f.id;}}>
                <Icon name="file" size={14} /><bdi>{f.path}</bdi>
                {#if changed(f)}<i class:staged={f.vcs.staged} class:dirty={f.editor !== null}></i>{/if}
              </button>
            {/each}
            {#if visible.length > 200}<small>{t('project.more_files')}</small>{/if}
            {#each removed.slice(0, 100) as file}
              <div class="removed"><del>{file.path}</del><small>{t(file.staged ? 'project.removed_staged' : 'project.removed')}</small></div>
            {/each}
          </div>
          <div class="source">
            {#if current}
              <div class="file-state">
                <bdi title={current.path}>{current.path}</bdi>
                <div class="versions">
                  {#if current.editor !== null}
                    <span class="dirty">{t('project.buffer',{n: current.editor})}</span><span>{t('project.dirty')}</span>
                  {:else}
                    <span class:modified={current.vcs.disk === 'modified'}>{label(current.vcs.disk)}</span>
                  {/if}
                  {#if current.vcs.staged}<span class="added">{t('project.staged')}</span>{/if}
                </div>
              </div>
              {#if detail}<p class="issue">{detail}</p>
              {:else if preview}
                <pre aria-label={t('project.preview')}><code>{preview.text}</code></pre>
                {#if preview.truncated}<small>{t('project.limited')}</small>{/if}
              {:else}<p>{t('project.loading')}</p>{/if}
              <div class="version">
                <span>{encoding(current.active)}</span>
                <span title={current.active.sha256}>{current.active.sha256.slice(0,8)}</span>
              </div>
            {:else}
              <p>{query ? t('project.empty') : mode === 'edits' ? t('project.nochanges') : t('project.nofiles')}</p>
            {/if}
          </div>
        </div>
      {/if}
      <footer>
        <span><Icon name="shield" size={13}/>{t('project.local')}</span>
        <span class:warn={!report.complete}>{report.complete ? t('project.complete') : t('project.partial')}</span>
        <span>{t('project.size',{size: Math.ceil(report.bytes/1024)})}</span>
      </footer>
    {/if}
  {/if}
</div>

<style>
  .exercise {
    margin-top: 12px; border: 1px solid var(--line2); border-radius: 15px; display: flex;
    gap: 12px; padding: 13px 15px; align-items: center; flex-wrap: wrap;
  }
  .review-link { cursor:pointer; padding:1px 0; margin:3px 0 0; font:inherit; font-size:12px; color:var(--ink-v); background:none; border:0 }
  .review-link:hover { text-decoration:underline }
  .exercise .context { min-width: 165px; }
  .exercise strong { font-size: 13px; white-space: normal; }
  .exercise small { font-size: 12px; line-height: 1.45; }
  .exercise .pick { display: flex; gap: 7px; align-items: center; margin-left: auto; }
  .exercise .pick select { font: inherit; font-size: 12px; padding: 6px 8px; max-width: 132px; }
  .pick .bt { font-size: 12px; padding: 8px 12px; }
  @container (width < 560px) {
    .exercise .pick { flex: 1 0 100%; }
    .exercise .pick select { flex: 1; max-width: none; min-width: 0; }
    .checks-tab :global(.icon), .tabs button span { display: none; }
  }
  @container (width < 410px) {
    .tabs { flex-wrap: wrap; }
    .tabs .search { flex-basis: 95%; max-width: none; margin: 1px 0; }
  }
  .project-scope { color: var(--ink); font-size: 13px; min-width: 0; }
  .start, .access {
    border-radius: 19px;
    border: 1px solid rgba(var(--v-rgb), .27);
    background: radial-gradient(ellipse at 50% 10%, rgba(var(--v-rgb), .17), transparent 70%), rgba(var(--v-rgb), .03);
    padding: 18px;
  }
  .start-actions { display:flex; justify-content:center; gap:8px; flex-wrap:wrap }
  .start { padding: 12px 18px 15px; display: flex; flex-direction: column; align-items: center; text-align: center; }
  .illustration { color: var(--ink-v); padding-right: 9px; height: 80px; }
  h4 { margin: 7px 0 6px; font-size: 18px; font-weight: 700; }
  p { line-height: 1.5; color: var(--ink2); }
  .start p { max-width: 427px; margin: 0 0 12px; }
  .exclude, .safe, .toolbar, .tabs, .search, .tabs button, .tree button, .versions, footer, footer span, .version {
    display: flex; align-items: center; gap: 7px;
  }
  .exclude { font-size: 12px; color: var(--ink2); cursor: pointer; margin-top: 10px; }
  .exclude input { margin: 0; width: 15px; height: 15px; accent-color: var(--v); }
  .safe { justify-content: center; font-size: 12px; color: var(--ink2); margin-top: 13px; }
  .safe :global(i), .added { color: var(--ok); }
  .issue, .removed { color: var(--bad); }
  .issue { text-align: center; }
  .toolbar { gap: 10px; }
  .context { flex: 1; min-width: 0; }
  strong, small { display: block; }
  strong, .branch, bdi { text-overflow: ellipsis; overflow: hidden; white-space: nowrap; min-width: 0; }
  strong { font-size: 15px; }
  small { font-size: 12px; color: var(--ink2); margin-top: 3px; }
  .folder { color: var(--ink-v); border-radius: 12px; width: 42px; height: 42px; background: rgba(var(--v-rgb), .15); display: grid; place-items: center; }
  .scope { width: 33px; height: 33px; padding: 0; justify-content: center; color: var(--ink-v); }
  .close { padding: 8px 12px; font-size: 12px; }
  .access, .omissions, .tree, pre { overflow: auto; scrollbar-width: thin; }
  .access { margin-top: 12px; line-height: 1.5; max-height: calc(100cqh - 137px); overflow-wrap: anywhere; }
  .access bdi { white-space: normal; }
  .access small { margin-top: 12px; color: var(--mute); }
  select { max-width: 100%; background: var(--island); border: 1px solid var(--line2); border-radius: 7px; padding: 3px; color: var(--ink); }
  .tabs { margin: 10px 0 8px; gap: 4px; }
  .tabs button, .tree button {
    cursor: pointer; border: 0; background: none; color: var(--ink2); font: inherit; font-size: 12px; min-width: 0;
    padding: 8px 10px; border-radius: 10px; transition: color .15s, background .15s;
  }
  .tabs button[aria-pressed=true], .tree .selected, .scope[aria-expanded=true] { background: rgba(var(--v-rgb), .17); color: var(--ink-v); }
  .tabs button:hover, .tree button:hover { background: rgba(var(--v-rgb), .12); color: var(--ink); }
  .tabs button span { opacity: .75; font-variant-numeric: tabular-nums; }
  .search { flex: 1; min-width: 0; max-width: 205px; margin-left: auto; padding: 6px 9px; color: var(--mute); border: 1px solid var(--line2); border-radius: 10px; }
  .search:focus-within { border-color: var(--v); }
  input[type=search] { font: inherit; font-size: 12px; background: none; color: var(--ink); outline: none; border: 0; width: 100%; min-width: 0; }
  .browser, .omissions {
    height: clamp(210px, calc(100cqh - 201px), 630px); min-height: 0;
    border: 1px solid var(--line2); border-radius: 14px; background: rgba(0, 0, 0, .15);
  }
  .browser { display: grid; grid-template-columns: 34% minmax(0,1fr); overflow: hidden; }
  .omissions { padding: 4px 12px; }
  .omissions > div { display: grid; grid-template-columns: 1fr 1.25fr; gap: 10px; padding: 12px 0; }
  .omissions > div + div { border-top: 1px solid var(--line); }
  .omissions span { color: var(--ink2); font-size: 12px; }
  .tree { min-width: 0; padding: 7px; background: rgba(255,255,255,.018); border-right: 1px solid var(--line); }
  .tree button { padding: 9px; text-align: left; gap: 6px; width: 100%; }
  .tree button i { flex: none; margin-left: auto; width: 6px; height: 6px; border-radius: 50%; background: var(--warn); }
  .tree button i.staged { background: var(--ok); }
  .tree button i.dirty { background: var(--v); }
  .removed { font-size: 12px; padding: 7px; overflow-wrap: anywhere; }
  .removed small { font-size: 11px; }
  .source { min-width: 0; min-height: 0; display: flex; flex-direction: column; }
  .source > p, .source > small { margin: 14px; font-size: 12px; }
  .file-state { padding: 10px 13px; border-bottom: 1px solid var(--line); }
  .file-state bdi { display: block; font-size: 13px; font-weight: 600; }
  .versions { color: var(--ink2); flex-wrap: wrap; margin-top: 4px; font-size: 11px; gap: 3px 8px; }
  .versions .dirty { color: var(--ink-v); }
  .modified, .warn { color: var(--warn); }
  pre { margin: 0; flex: 1; padding: 10px 13px; tab-size: 2; font-size: 12px; line-height: 1.6; color: var(--ink-v); user-select: text; }
  code { font-family: 'Cascadia Code', 'Consolas', monospace; }
  .version { padding: 6px 12px; border-top: 1px solid var(--line); font-size: 11px; justify-content: space-between; color: var(--mute); }
  footer { margin-top: 11px; gap: 15px; font-size: 12px; color: var(--ink2); }
  footer span:last-child { margin-left: auto; }
  @container (width < 525px) {
    .tabs button { padding-inline: 7px; }
    .tree { padding: 3px; }
    .tree button { padding-inline: 5px; }
    .tree :global(.icon) { display: none; }
    .browser { grid-template-columns: 32% minmax(0,1fr); }
  }
</style>

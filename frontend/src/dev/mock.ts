import { version as appVersion } from '../../package.json';
import {codeFixture} from './code';
import { t as uiText } from '../lib/i18n';
import {simultaneous} from './parallel';
import type {Language} from '../lib/code/evidence';
import {flowStartFixture} from './flowStarts';
import {flowFixture,selectionPath,telegramPath} from './flows';
import {replayFixture} from './replay';
import {gameFixture} from './games';
import {paperFixture} from './papers';
import {editorFixture} from './paper-editor';
import {demoFixture} from './demonstration';
import {fakeBook,fakeTrial} from './widgetEditor';
// Development-only preview without Tauri: open http://localhost:5173/?mock=chat
// Scenarios: island, listen, think, speak, chat, cards, av, reminder, confirm, high, long, settings.
// `&page=providers|permissions|tools|memory|extensions|voice|island|hotkeys|costs|journal|general` picks a settings page, `&timer` shows a countdown, `&narrow` hides the avatar column,
// `&cloud` switches the voice page to the provider engine, `&drama` to Drama 3 with expressive speech on,
// FFmpeg on the tools page: not found by default, `&ffmpeg` found in PATH, `&ffmpeg_dl` downloaded by Mika,
// `&ffmpeg_gpl` a GPL build, `&ffmpeg_bad` a saved path without ffmpeg.exe, `&ffmpeg_fail` a download that fails its checksum,
// `?view=avatar&mock=speak` shows the desktop avatar window. Not bundled into production builds.
// Day summary and spending: scenario `day` is the card of the day and the evening summary, scenario `costs` the card of spending and a budget warning;
// `&page=costs` is the settings page of spending: `&costs_empty` nothing counted and no limits, `&costs_over` the day limit passed,
// `&costs_noprice` a model without a price, requests without token data and a second currency; `&evening` turns the evening summary on (tools page);
// `&costs_free` only a local model was used: nothing spent, which is not «the price is unknown».
// With `&costs_over` the page also says that her own paid work is on hold (the switch under the budget turns that off).
// Scenario `tgvoice`: a command that came as a Telegram voice message. Telegram on the extensions page:
// `&tgvoice` voice messages in and voice replies on, `&tgvoice_in` voice messages in only, `&nostt` no recognition model.
// `&moodvoice` turns on the mood direction switch of the voice page.
// Epic 18: scenario `dictation` walks the island through a dictation into another program (`&blind` shows the refusal instead),
// scenario `screen_ask` opens the chat with the card of a window picture (`&mic` enables its voice button, `&screen_off` makes the send fail),
// `?mock=settings&page=hotkeys` is the hotkeys page: `&dictation` and `&screen_ask` turn the two actions on, `&hk_taken` leaves dictation
// without a free combination, `&mic` and `&screen` are the privacy switches, `&nostt` means no speech recognition model is set.
// `&needs` on the hotkeys page makes an action whose master switch (`&mic`, `&screen`) is off wait for it; `&gone` in scenario
// `screen_ask` lets the app throw the picture away after three seconds.
// Events and watching: scenario `events` (a scenario is made and runs, a watch is set and tells), `event_confirm` (the question
// before a scenario is saved; `&long` with an instruction of 300 characters, `&inchat` inside the chat). On the extensions page:
// `&noevents` no scenarios and no watches, `&events_off` scenarios on pause.
// Background jobs: `bgjob` a compression that went to the background and a second job waiting in the queue (`&fail`: the first one fails),
// `folder` a whole folder as one job, `folderask` its confirm card, `recask` the confirm card of a screen recording
// (`&ofwindow`: of one window with a long title), `rec&window` the ordinary window with the red dot of a recording,
// `rec` the island with the red dot of a recording (`&inchat`: the chat with its card, `&done`: it ends with a file).
// Deep search: `research` runs one in the chat (`&partial` a report cut by the time limit, `&fail` a search that found nothing),
// `research_ask` shows its confirm card (`&high` with a token limit above 100 thousand, `&inchat` inside the chat);
// `&research_high` shows the settings block on the tools page with such a limit.
// Backup block on the general page (`?mock=settings&page=general`): `&backup_plain` a copy without a password,
// `&backup_wrong` every password is refused, `&backup_newer` a copy of a newer format, `&backup_fail` the export fails,
// `&backup_cancel` the file dialog is cancelled, `&backup_keysfail` one key is not written. The copy holds three scenarios
// by event: one of an instruction, one of a saved command the copy holds, one of a command that is nowhere.
// `?mock=chat&welcome` shows the restore link on the first-run screen.
// Journal: scenario `journal` opens the journal page of the settings with rows of every level and category, a long row,
// a row of several lines and the line about a run that was cut short; a new row is written every three seconds, so «follow»
// has something to show. `&notice` stops in the chat with the notice of that run (its link opens the page), `&journal_empty`
// is an empty journal, `&journal_fail` makes reading the next page and saving the settings fail, `&journal_cancel` closes
// the save dialog without a file. `?mock=settings&page=journal` is the same page without the unclean run.
// Full stop (decision 0045): scenario `paused` speaks, hears «стоп», says what stopped and shows the calm paused island;
// `&inchat` shows it in the chat, `&addressed` sends a message after four seconds: the pause ends with the line of what it skipped.
// Quick commands and sleep (decision 0050): scenario `quick` runs «тише» without the model (the tool row and a short
// reply), then «усни»: her line and the island «Сплю — позови по имени»; `&inchat` shows it in the chat, `&addressed`
// wakes her after four seconds with the line of what the sleep skipped. The voice page has the switch «Быстрые команды»
// (`&noquick` has it off).
// Skills (decision 0047): scenario `skills` does three actions in a row and shows the chip «Сохранить как навык» under the
// reply; a click saves the skill (`&stale` makes the recording old, so the click is refused). The extensions page lists
// the skills with their steps; `&noskills` shows none, `&nosuggest` has the offers switched off.
// `&lang=en` starts the preview in English; the language picker on `&page=general` and on `&welcome` switches it in place.
// Themes (decision 0049): `&theme=sakura` (violet, night, sakura, mint, amber, graphite) starts any scenario in that theme,
// `&accent=40c0a0` with an own accent; the tiles and the colour on `?mock=settings&page=island` switch it in place.
// Attachments (decision 0053): scenario `attach` opens the chat with a message that has a picture and a log, two
// files waiting under the field (a picture, so the hint shows, and a text that was cut), then drags a file over
// the window and drops it (`&drop` keeps the drag going). The paperclip adds two files from a pretend dialog and
// refuses a third; a pasted picture comes as `image.png`, any other paste as `вставка.txt`. Sending shows the chips
// under the message and empties the list.
// Companion in games (decision 0054): scenario `companion` opens the chat with two lines of the companion and the faces
// that go with them. On the tools page (`?mock=settings&page=tools`) the switch «Напарник в играх» asks before it turns
// on; `&companion` has it on already, `&noscreen` has «Экран» off (turning on only explains, an enabled one says it waits).

import {dayFixture} from './day';
import {mockInbox} from './inbox';
import {mockCounters} from './load';
import {mockPlayers} from './player';
import {demoReferences} from './reference';
import {demoPlaces} from './places';
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';
import { emit } from '@tauri-apps/api/event';
import { clock } from '../lib/chat';

const LONG_COMMAND =
  'Get-ChildItem "$env:USERPROFILE\\Downloads" -Recurse | Where-Object { $_.Length -gt 100MB } | Sort-Object Length -Descending | ' +
  'Select-Object FullName, @{n="GB";e={[math]::Round($_.Length/1GB,2)}} | Export-Csv "$env:TEMP\\big-files.csv" -NoTypeInformation; '.repeat(4);

const ASSESSMENTS = {
  confirm: {
    level: 'medium',
    summary: 'Выполнить команду PowerShell',
    target: 'Get-ChildItem "$env:USERPROFILE\\Downloads" | Sort-Object Length -Descending | Select-Object -First 10',
    reason: 'Только читает список файлов. Ничего не меняет.',
    scope: 'get-childitem',
  },
  sysinfo: {
    level: 'medium',
    summary: 'Выполнить команду PowerShell',
    target: 'Get-Process | Sort-Object CPU -Descending | Select-Object -First 5',
    reason: 'команда только читает данные',
    scope: 'get-process | sort-object cpu -descending | select-object -first 5',
    rule_class: 'system_info',
  },
  high: {
    level: 'high',
    summary: 'Удалить всё из папки «Загрузки»',
    target: 'Remove-Item "$env:USERPROFILE\\Downloads\\*" -Recurse -Force',
    reason: 'Удалит 214 файлов (3,8 ГБ) мимо корзины. Восстановить не получится.',
    scope: '*',
  },
  long: {
    level: 'medium',
    summary: 'Выполнить команду PowerShell',
    target: LONG_COMMAND,
    reason: 'Читает список файлов и пишет отчёт во временную папку. Причина тоже бывает длинной и тогда переносится на вторую строку.',
    scope: 'get-childitem',
  },
} as const;

const WEATHER = {
  kind: 'weather',
  city: 'Пермь',
  temp: -10,
  feels: -16,
  wind: 6,
  text: 'ясно',
  days: [
    { date: '2026-11-11', min: -12, max: -9, text: 'ясно' },
    { date: '2026-11-12', min: -7, max: -4, text: 'снег' },
    { date: '2026-11-13', min: -9, max: -6, text: 'ясно' },
    { date: '2026-11-14', min: -5, max: -2, text: 'облачно' },
  ],
};

const REPLY = 'Изучила информацию. Сегодня −10 и ветер, оденься потеплее. Завтра потеплеет до −4, пойдёт снег.';

/** The card of the tool `day_summary`. */
const DAY_CARD = {
  kind: 'day_summary',
  date: '2026-11-14',
  title: 'пятница, 14 ноября',
  app_total: '6 ч 20 мин',
  apps: [
    { name: 'VS Code', seconds: 11100, text: '3 ч 05 мин' },
    { name: 'Chrome', seconds: 6000, text: '1 ч 40 мин' },
    { name: 'Telegram', seconds: 2100, text: '35 мин' },
  ],
  counts: [
    { id: 'focus', value: '50 мин' },
    { id: 'meetings', value: '2' },
    { id: 'todos', value: '3' },
    { id: 'reminders', value: '2' },
    { id: 'tasks', value: '2' },
  ],
  spent: '12,40 ₽',
};

/** The card of the tool `cost_report`. */
const COST_CARD = {
  kind: 'cost_report',
  label: 'сегодня',
  totals: [{ currency: 'RUB', cost: 12.4, text: '12,40 ₽' }],
  budget: {
    currency: 'RUB',
    day_spent: 12.4,
    day_limit: 100,
    day_share: 12,
    month_spent: 310,
    month_limit: 2000,
    month_share: 15,
    day_text: '12,40 ₽ из 100 ₽',
    month_text: '310 ₽ из 2 000 ₽',
  },
  kinds: [
    { kind: 'chat', name: 'ответы модели', money: '9,10 ₽', units: '310 тыс. токенов', requests: 84, free: false },
    { kind: 'speech', name: 'озвучка', money: '3,10 ₽', units: '2,9 тыс. знаков', requests: 41, free: false },
    { kind: 'transcription', name: 'распознавание речи', money: '0,20 ₽', units: '4 мин 10 с', requests: 6, free: false },
  ],
  unpriced: 3,
  blind: 2,
  free: false,
};

const EVENING_REMARK = {
  type: 'remark',
  kind: 'day',
  text: 'Итог дня:\nСегодня ты шесть часов двадцать минут провёл за компьютером, больше всего в VS Code. Закрыл три дела и был на двух встречах. Завтра в 9:30 планёрка — составить план на день?',
};

const SIGNS: Record<string, string> = { RUB: '₽', USD: '$', EUR: '€' };

/** Money as the core writes it; enough for a preview. */
function moneyText(cost: number, code: string): string {
  const digits = Number.isInteger(cost) ? 0 : 2;
  const n = new Intl.NumberFormat('ru-RU', { minimumFractionDigits: digits, maximumFractionDigits: digits }).format(cost);
  return SIGNS[code] ? `${n} ${SIGNS[code]}` : n;
}

interface MockPrice {
  provider: string;
  model: string;
  currency: string;
  input_mtok: number;
  output_mtok: number;
  per_kchar: number;
  per_minute: number;
  per_image: number;
}

/** One model of one kind in a report of spending. `cost` in roubles, `null` when there is no money. */
function usageLine(kind: string, model: string, requests: number, units: string, cost: number | null, extra: Record<string, unknown> = {}) {
  return {
    kind,
    provider: 'routerai.ru',
    model,
    requests,
    blind: 0,
    unpriced: 0,
    tokens_in: 0,
    tokens_cached: 0,
    tokens_out: 0,
    chars: 0,
    seconds: 0,
    images: 0,
    units,
    cost: cost === null ? [] : [{ currency: 'RUB', cost, text: moneyText(cost, 'RUB') }],
    free: false,
    price: 'list',
    ...extra,
  };
}

type MockLine = ReturnType<typeof usageLine>;

const COST_ORDER = ['chat', 'vision', 'speech', 'transcription', 'image', 'embedding'];

/** A report as the core builds it from the lines of models. */
function costReport(models: MockLine[], from: string, to: string, main: string) {
  const sum = (lines: MockLine[]) => {
    const by = new Map<string, number>();
    for (const l of lines) for (const m of l.cost) by.set(m.currency, (by.get(m.currency) ?? 0) + m.cost);
    return [...by.entries()]
      .filter(([, cost]) => cost > 0)
      .sort(([a], [b]) => Number(b === main) - Number(a === main))
      .map(([currency, cost]) => ({ currency, cost: Math.round(cost * 100) / 100, text: moneyText(Math.round(cost * 100) / 100, currency) }));
  };
  const count = (lines: MockLine[], field: 'requests' | 'unpriced' | 'blind') => lines.reduce((n, l) => n + l[field], 0);
  const kinds = COST_ORDER.map((kind) => models.filter((l) => l.kind === kind))
    .filter((lines) => lines.length > 0)
    .map((lines) => ({
      ...lines[0],
      provider: '',
      model: '',
      requests: count(lines, 'requests'),
      unpriced: count(lines, 'unpriced'),
      blind: count(lines, 'blind'),
      cost: sum(lines),
      price: 'none',
    }));
  const totals = sum(models);
  const requests = count(models, 'requests');
  // Every request has its money and the money is zero: a local model.
  const free = requests > 0 && totals.length === 0 && models.every((l) => l.free);
  return { from, to, totals, kinds, models, requests, unpriced: count(models, 'unpriced'), blind: count(models, 'blind'), free };
}
/** A background job as the job board sends it. */
interface MockJob {
  mark?: import('../lib/bgjobs').Mark;
  id: number;
  kind: string;
  title: string;
  state: 'queued' | 'running' | 'stopping' | 'done' | 'failed' | 'stopped';
  live: boolean;
  share: number;
  note?: string;
  text?: string;
  data?: unknown;
}

const REC_TITLE = 'Записать экран';
const REC_FILE = String.raw`C:\Users\me\Videos\Mika\Запись экрана 2026-11-14 15-30-05.mp4`;
const FOLDER_TITLE = 'Сжать 12 видео из папки «Отпуск» до 720p (1,8 ГБ, 47:10)';
const FOLDER_OUT = String.raw`C:\Users\me\Videos\Отпуск\720p`;

/** Confirm cards of the folder tool and of screen recording, the target in lines as the tools write it. */
const JOB_ASKS = {
  folderask: {
    tool: 'av_folder',
    user: 'Сожми все видео из папки «Отпуск» до 720p',
    assessment: {
      level: 'medium',
      summary: FOLDER_TITLE,
      target: [
        String.raw`C:\Users\me\Videos\Отпуск → ` + FOLDER_OUT,
        'день1.mp4, день2.mp4, день3.mp4, день4.mp4, день5.mp4 и ещё 7',
        'Не подходят 2: титры.mp4 — уже меньше нужного размера; обрывок.avi — файл не читается',
      ].join('\n'),
      reason: 'исходные файлы не меняются, результаты — новые файлы; работа пойдёт в фоне',
      scope: String.raw`compress: c:\users\me\videos\отпуск -> c:\users\me\videos\отпуск\720p`,
    },
  },
  recask: {
    tool: 'screen_record',
    user: 'Запиши экран вместе с моим голосом',
    assessment: {
      level: 'high',
      summary: REC_TITLE,
      target: ['Микрофон: записывается', 'Звук компьютера: записывается', 'Длина: до 30 минут', 'Экран: монитор 1, 2560×1440', `Файл: ${REC_FILE}`].join('\n'),
      reason: 'запись экрана и звука включается только с твоего подтверждения, каждый раз заново; на окнах с паролями и оплатой запись встаёт на паузу',
      scope: 'экран',
    },
  },
} as const;

/** The same card for one window: its title is the page's own text, sixty characters of it. */
const REC_WINDOW_ASK = {
  tool: 'screen_record',
  user: 'Запиши окно браузера вместе с моим голосом',
  assessment: {
    level: 'high',
    summary: 'Записать окно chrome',
    target: [
      'Микрофон: записывается',
      'Звук компьютера: записывается',
      'Длина: до 30 минут',
      'Окно: «Отчёт за третий квартал — сводная таблица продаж по региона…» (chrome.exe), 1920×1040',
      `Файл: ${REC_FILE}`,
    ].join('\n'),
    reason:
      'запись экрана и звука включается только с твоего подтверждения, каждый раз заново; на окнах с паролями и оплатой запись встаёт на паузу; окно пишется, пока его программа на переднем плане',
    scope: 'chrome.exe',
  },
} as const;

const RESEARCH_QUESTION = 'Чем тепловой насос «воздух-вода» отличается от «грунт-вода» для дома 120 м², и что выгоднее';
const RESEARCH_FOLDER = String.raw`C:\Users\me\Documents\Mika\Research`;
const RESEARCH_MODEL = 'mistralai/mistral-nemo';

const RESEARCH_REPORT = {
  kind: 'research_report',
  path: `${RESEARCH_FOLDER}\\2026-11-14 12-30 Чем тепловой насос воздух вода отличается от грунт.md`,
  title: RESEARCH_QUESTION,
  sources: 6,
  unread: 3,
  unsourced: 1,
  llm_calls: 9,
  tokens: 38200,
  seconds: 143,
  limits: [] as string[],
};

/** The confirm card of a deep search: medium by default, high above 100 thousand tokens. */
const researchAssessment = (high: boolean) => ({
  level: high ? 'high' : 'medium',
  summary: `Глубокий поиск: «${RESEARCH_QUESTION}»`,
  target: `Лимиты: поисков до 5, страниц до 8, минут до 5, токенов до ${high ? 150 : 50} тыс. по оценке, без скрытых рассуждений модели.\nОбращений к модели ${RESEARCH_MODEL}: до 10, каждое платное.\nОтчёт: ${RESEARCH_FOLDER}`,
  reason: high ? 'лимит больше 100 тыс. токенов: такой поиск спрашивается каждый раз' : 'запросы уйдут в DuckDuckGo, тексты страниц — модели; запишет один файл .md',
  scope: `5/8/5/${high ? 150000 : 50000} ${RESEARCH_MODEL} -> ${RESEARCH_FOLDER.toLowerCase()}`,
});

// A copy made on another PC, as the backup commands describe it.
const BACKUP_SAFETY = String.raw`C:\Users\me\AppData\Roaming\Mika\backups\before-restore.mikabackup`;

const BACKUP_FILE = {
  path: String.raw`D:\Копии\mika-backup-2026-11-14.mikabackup`,
  name: 'mika-backup-2026-11-14.mikabackup',
  bytes: 4_812_300,
  created_at: '2026-11-14T15:30:00+05:00',
  device: 'OLD-PC',
  app_version: '0.3.3',
  encrypted: true,
  keys: 5,
  newer_app: false,
};

const BACKUP_OFF = [
  { id: 'microphone' },
  { id: 'screen' },
  { id: 'dictation' },
  { id: 'telegram' },
  { id: 'telegram_voice' },
  { id: 'web' },
  { id: 'briefing' },
  { id: 'evening' },
  { id: 'mcp', count: 1 },
  { id: 'docs', count: 1 },
];
// Scenarios by event of the copy: the second runs a saved command the copy holds, the third one it does not.
const BACKUP_SCENARIOS = [
  {
    name: 'Наушники',
    event: 'audio_connected',
    filter: 'sony',
    idle_min: 0,
    action: { kind: 'instruction', text: 'Включи музыку и сделай громкость 30' },
    cooldown_s: 60,
    max_per_day: 20,
    command_in_file: false,
    command_here: false,
  },
  {
    name: 'Работа',
    event: 'app_started',
    filter: 'code.exe',
    idle_min: 0,
    action: { kind: 'command', text: 'Рабочий режим' },
    cooldown_s: 300,
    max_per_day: 5,
    command_in_file: true,
    command_here: false,
  },
  {
    name: 'Ушёл',
    event: 'user_away',
    filter: '',
    idle_min: 15,
    action: { kind: 'command', text: 'Тишина' },
    cooldown_s: 3600,
    max_per_day: 10,
    command_in_file: false,
    command_here: false,
  },
];
const BACKUP_DOCS = [String.raw`C:\Users\old\Documents\Работа`];

const BACKUP_PREVIEW = {
  file: BACKUP_FILE,
  categories: [
    { id: 'settings', in_file: 1, here: 1, available: true, selected: true },
    { id: 'history', in_file: 1520, here: 12, available: true, selected: true },
    { id: 'memory', in_file: 34, here: 0, available: true, selected: true },
    { id: 'notes', in_file: 9, here: 2, available: true, selected: true },
    { id: 'todos', in_file: 4, here: 0, available: true, selected: true },
    { id: 'reminders', in_file: 3, here: 1, available: true, selected: true },
    { id: 'tasks', in_file: 2, here: 0, available: true, selected: false },
    { id: 'commands', in_file: 2, here: 0, available: true, selected: true },
    { id: 'scenarios', in_file: 3, here: 1, available: true, selected: true },
    { id: 'rules_deny', in_file: 1, here: 0, available: true, selected: true },
    { id: 'rules_allow', in_file: 4, here: 1, available: true, selected: false },
    { id: 'secrets', in_file: 5, here: 2, available: true, selected: true },
  ],
  allow_rules: [
    { tool: 'open_app', pattern: 'проводник' },
    { tool: 'run_shell', pattern: 'get-childitem' },
    { tool: 'run_shell', pattern: 'class:system-info' },
    { tool: 'av_convert', pattern: String.raw`c:\видео -> c:\видео` },
  ],
  allow_rules_total: 4,
  allow_rules_dropped: 0,
  tasks: [
    { text: 'Расскажи погоду и что в календаре', due_at: 1794366000, repeat: 'daily' },
    { text: 'Проверь, ответили ли в рабочем чате', due_at: 1794300600, repeat: 'every:30' },
  ],
  tasks_total: 2,
  scenarios: BACKUP_SCENARIOS,
  scenarios_total: 3,
  secrets: [
    { kind: 'llm_openai', name: null, replaces: true },
    { kind: 'speech', name: null, replaces: false },
    { kind: 'telegram', name: null, replaces: false },
    { kind: 'calendar', name: null, replaces: false },
    { kind: 'mcp', name: 'files', replaces: false },
  ],
  addresses: [
    { purpose: 'llm', incoming: 'https://routerai.ru/api/v1', current: 'https://api.openai.com/v1', changed: true, key_here: true, key_in_file: true },
  ],
  mcp: [
    {
      name: 'files',
      target: String.raw`npx -y @modelcontextprotocol/server-filesystem C:\data`,
      was_enabled: true,
      current: '',
      changed: true,
      token_here: false,
      token_in_file: true,
    },
  ],
  telegram: { was_enabled: true, user_id: 123456789, current: 0, changed: true, token_here: true, token_in_file: true },
  switched_off: BACKUP_OFF,
  docs_folders: BACKUP_DOCS,
  schema_newer: false,
  skipped_unknown: 0,
  dropped_rows: 0,
  safety_copy: BACKUP_SAFETY,
};

const BACKUP_RESULT = {
  restored: BACKUP_PREVIEW.categories.map((c) => ({ id: c.id, count: c.in_file })),
  keys_written: 5,
  keys_failed: [] as { kind: string; name: string | null }[],
  switched_off: BACKUP_OFF,
  docs_folders: BACKUP_DOCS,
  scenarios_without_command: 0,
  restart_needed: true,
  config_error: null,
  safety_copy: BACKUP_SAFETY,
};

/** A row of the journal as the journal commands send it. */
interface MockRow {
  seq: number | null;
  t: string;
  level: 'error' | 'warn' | 'info' | 'debug';
  category: string;
  message: string;
}

const JOURNAL_LONG =
  'ffmpeg exited with code 1 after 41.3 s: job 7 (video_compress), input 245 MB, 12:31, h264 1920x1080; ' +
  'last line: [libx264 @ 000001d5c0a4f3c0] Error while opening encoder - maybe incorrect parameters such as bit_rate, rate, width or height. ' +
  'The unfinished file was removed. The queue goes on with job 8 (av_convert). ' +
  'Arguments: <hidden 212 chars>. Free space on the target disk: 18.4 GB. Hardware encoder: none, software x264 with preset medium. ' +
  'The same input failed 2 times today.';

const JOURNAL_LINES = [
  'request failed: provider=routerai.ru model=mistralai/mistral-nemo 2210 ms, http=500, retries=3',
  'body: {"error":{"message":"upstream timeout","type":"server_error"}}',
  'the turn ended with an error shown in the chat',
].join('\n');

/** One row of every level and of every category; the same texts are written again and again further back. */
const JOURNAL_SAMPLES: [MockRow['level'], string, string][] = [
  ['info', 'turn', 'turn finished: turn=12 outcome=ok ms=4800 steps=2 tools=1 reply_chars=148'],
  ['info', 'voice', 'synthesis done: 148 chars, 620 ms, engine=provider'],
  ['info', 'llm', 'request done: provider=routerai.ru model=mistralai/mistral-nemo 1840 ms, tokens in=2140 out=96, stop=stop, http=200, retries=0'],
  ['info', 'tool', 'tool call finished: turn=12 tool=open_app risk=low decision=rule ms=212 outcome=ok'],
  ['debug', 'llm', 'retry 1 of 3 after http=429, wait 800 ms'],
  ['info', 'llm', 'request done: provider=routerai.ru model=mistralai/mistral-nemo 960 ms, tokens in=1980 out=41, stop=tool_calls, http=200, retries=1'],
  ['info', 'turn', 'turn started: turn=12 source=window chars=42 expanded=false waited_ms=0'],
  ['error', 'jobs', JOURNAL_LONG],
  ['warn', 'costs', 'day budget at 80%: 80.40 of 100 RUB'],
  ['info', 'policy', 'question asked in the island: run_shell, risk=medium; answer=once'],
  ['warn', 'tool', 'tool call finished: turn=11 tool=run_shell risk=medium decision=asked_yes ms=30012 outcome=error error=<hidden 38 chars>'],
  ['error', 'llm', JOURNAL_LINES],
  ['warn', 'telegram', 'polling failed: connection reset by peer; next try in 5 s'],
  ['info', 'telegram', 'incoming: voice, 7 s'],
  ['error', 'mcp', 'server "files" exited with code 1'],
  ['info', 'mcp', 'server "remote" started: 4 tools'],
  ['info', 'events', 'scenario 3 fired: audio_connected'],
  ['debug', 'events', 'scenario 5 skipped: pause of 2 h is not over'],
  ['info', 'jobs', 'job 6 finished: av_convert, 19.8 s'],
  ['info', 'backup', 'copy created: 12 categories, 4.6 MB, encrypted'],
  ['info', 'update', 'check done: no newer version'],
  ['warn', 'hotkeys', 'registration refused: Ctrl+Alt+D is taken by another program'],
  ['info', 'web', 'deep search finished: searches=5 pages=8 sources=6, 143 s'],
  ['warn', 'web', 'guarded client refused https://example.com/v1/items?key=***: private address'],
  ['warn', 'lib', 'reqwest: connection closed before message completed'],
  ['debug', 'voice', 'microphone opened: 16000 Hz, mono'],
  ['info', 'voice', 'recognition done: 1840 ms, 4.2 s of audio, ok'],
  ['info', 'app', 'settings saved: log, voice'],
  ['info', 'app', 'Mika 0.4.0 started: Windows build 26100, lang=ru, switches: speak, web, costs'],
  ['warn', 'app', 'the previous run did not exit cleanly'],
  ['error', 'app', 'panic at crates/mika-gui/src/window.rs:276: called `Option::unwrap()` on a `None` value'],
];

/** A time as the journal writes it: RFC 3339 with milliseconds and the local offset. */
function journalStamp(ms: number): string {
  const d = new Date(ms);
  const two = (n: number) => String(n).padStart(2, '0');
  const offset = -d.getTimezoneOffset();
  const zone = `${offset < 0 ? '-' : '+'}${two(Math.floor(Math.abs(offset) / 60))}:${two(Math.abs(offset) % 60)}`;
  return (
    `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}T${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}` +
    `.${String(d.getMilliseconds()).padStart(3, '0')}${zone}`
  );
}

/** 260 rows, newest first, the oldest from days ago. Only the newest 120 are «in memory» and have a number. */
function journalRows(): MockRow[] {
  const now = Date.now();
  const rows: MockRow[] = [];
  for (let i = 0; i < 260; i += 1) {
    const [level, category, message] = JOURNAL_SAMPLES[i % JOURNAL_SAMPLES.length];
    // Every row a little further back, with a jump of a day after each hundred.
    const at = now - 4000 - i * 97_531 - Math.floor(i / 100) * 24 * 3_600_000;
    rows.push({ seq: i < 120 ? 120 - i : null, t: journalStamp(at), level, category, message });
  }
  return rows;
}

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

// ---- avatar models ----
// `&model` gives one model with stand-in portraits; `&vrm` also serves the file
// `src/dev/sample.vrm` as that model (the file is not in the repository);
// `&nostills` starts it without portraits, so the page draws them itself.

const MOCK_MODEL_ID = '0123456789abcdef';
const MOCK_MODEL_2 = 'fedcba9876543210';
const MOCK_EMOTIONS = ['neutral', 'joy', 'shy', 'surprise', 'sad', 'angry', 'think', 'wink', 'sleepy', 'worry'];
const MOCK_EXPRESSIONS = ['happy', 'angry', 'sad', 'relaxed', 'surprised', 'aa', 'ih', 'ou', 'ee', 'oh', 'blink', 'blinkLeft', 'blinkRight', 'Blush'];

interface MockSlot {
  source: 'auto' | 'manual';
  mix: [string, number][];
  gaze?: [number, number];
}

/** The slot as the program fills it; the same table as `auto_slot` in mika-core, for the expressions above. */
function mockAutoSlot(emotion: string): MockSlot {
  const mixes: Record<string, MockSlot> = {
    neutral: { source: 'auto', mix: [] },
    joy: { source: 'auto', mix: [['happy', 1]] },
    shy: { source: 'auto', mix: [['Blush', 1]] },
    surprise: { source: 'auto', mix: [['surprised', 1]] },
    sad: { source: 'auto', mix: [['sad', 1]] },
    angry: { source: 'auto', mix: [['angry', 1]] },
    think: { source: 'auto', mix: [], gaze: [-15, 15] },
    wink: { source: 'auto', mix: [['blinkLeft', 1], ['happy', 0.5]] },
    sleepy: { source: 'auto', mix: [['relaxed', 0.5], ['blink', 0.6]] },
    worry: { source: 'auto', mix: [['sad', 0.5], ['surprised', 0.2]] },
  };
  return mixes[emotion];
}

export function mockProfile(title: string) {
  return {
    version: 1,
    format: 'vrm',
    spec: '1.0',
    title,
    author: 'Автор модели',
    license: 'https://vrm.dev/licenses/1.0/; everyone; personalNonProfit',
    expressions: MOCK_EXPRESSIONS,
    slots: Object.fromEntries(MOCK_EMOTIONS.map((e) => [e, mockAutoSlot(e)])) as Record<string, MockSlot>,
    lip: 1,
  };
}

/** A stand-in portrait: a flat face of its own colour for each emotion, base64 PNG. */
function mockStill(name: string): string {
  const full = name === 'full';
  const canvas = document.createElement('canvas');
  canvas.width = full ? 192 : 96;
  canvas.height = full ? 256 : 96;
  const g = canvas.getContext('2d')!;
  const emotion = name.replace('-talk', '');
  const hue = (MOCK_EMOTIONS.indexOf(emotion) + 1) * 36;
  if (!full) {
    g.fillStyle = `hsl(${hue} 55% 30%)`;
    g.fillRect(0, 0, 96, 96);
  }
  const cx = canvas.width / 2;
  const cy = full ? 70 : 50;
  if (full) {
    g.fillStyle = 'hsl(260 40% 40%)';
    g.beginPath();
    g.roundRect(cx - 55, 110, 110, 160, 30);
    g.fill();
  }
  g.fillStyle = '#ffe3d2';
  g.beginPath();
  g.arc(cx, cy, 30, 0, Math.PI * 2);
  g.fill();
  g.fillStyle = '#2a2140';
  g.fillRect(cx - 14, cy - 8, 6, 6);
  g.fillRect(cx + 8, cy - 8, 6, 6);
  g.beginPath();
  if (name.endsWith('-talk')) g.ellipse(cx, cy + 13, 6, 5, 0, 0, Math.PI * 2);
  else g.rect(cx - 7, cy + 12, 14, 2);
  g.fill();
  if (!full) {
    g.fillStyle = '#fff';
    g.font = '10px sans-serif';
    g.textAlign = 'center';
    g.fillText(emotion, cx, 92);
  }
  return canvas.toDataURL('image/png').split(',')[1];
}

const MOCK_STILL_NAMES = [...MOCK_EMOTIONS.flatMap((e) => [e, `${e}-talk`]), 'full'];

/** A skill as the extensions page gets it. */
interface MockSkill {
  id: number;
  name: string;
  description: string;
  params: { name: string; about: string }[];
  steps: { tool: string; args: Record<string, unknown> }[];
}

const MORNING_SKILL: MockSkill = {
  id: 3,
  name: 'Утро',
  description: 'почта, погода и тише звук',
  params: [],
  steps: [
    { tool: 'open_url', args: { url: 'https://mail.example.com' } },
    { tool: 'get_weather', args: { city: 'Омск' } },
    { tool: 'volume', args: { action: 'set', level: 30 } },
  ],
};

let mockSkills: MockSkill[] = [
  {
    id: 1,
    name: 'Открой проект',
    description: 'программа, папка проекта и музыка',
    params: [{ name: 'app', about: 'какую программу' }],
    steps: [
      { tool: 'open_app', args: { name: '{{app}}' } },
      { tool: 'open_path', args: { path: 'C:\\Users\\me\\Projects\\site' } },
      { tool: 'media_control', args: { action: 'play' } },
    ],
  },
];
let skillOffers = true;

import introForNote from '../../../crates/mika-tools/assets/mika-intro.ogg?inline';

export async function install(scenario: string) {
  const params = new URLSearchParams(location.search);
  let quiet = params.has('quiet');
  const mailReview=mockInbox();
  const chart=mockCounters();
  const mixer=mockPlayers(params.has('mix'));
  const reference=demoReferences(params.has('references'));
  const places=demoPlaces(params.has('places'));
  let homeInput: { name: string; source: string } | null = params.has('remembered') ? {name:'USB Audio',source:'voice'} : null;
  let micState = params.has('lesson') ? 'point' : '';
  let micInput = 'Headset';
  let micSeq = 1;
  const demonstration=demoFixture();
  const game=gameFixture();
  const paper=paperFixture();
  const editor=editorFixture();
  const flows=flowFixture();
  type SelectionVersion=import('../lib/flows/model').Version;
  let selectionSerial=0;
  let selectionTicket:{id:string;handle:string;version?:SelectionVersion}|null=null;
  function selectionPlan(version:SelectionVersion){
    const heads=flows({action:'list'}) as import('../lib/flows/model').Head[];
    if(!heads.some(h=>h.version.id===version.id&&h.version.revision===version.revision))throw new Error('stale');
    const plan=selectionPath(flows({action:'read',version}) as import('../lib/flows/model').Flow);
    if(!plan)throw new Error('stale');
    return plan;
  }
  const replayTask=replayFixture(flows,params.get('lang')==='en');
  const flowStarts=flowStartFixture(flows,params.has('triggerEvents'));
  const personalWidgets=fakeBook(!params.has('oneScreen'));
  let otherField=0;
  let widgetEnabled = false;
  let widgetIndex = 0;
  let widgetPoll = 0;
  const micChanged = () => emit('mika://ui', { action:'mic_lesson', available: !!micState });
  let noteReady = params.has('note');
  let noteId = 1;
  let noteOrigin=String(noteId);
  let telegramSerial=0;
  let telegramTicket:{version:SelectionVersion;id:string;spent:boolean}|null=null;
  function telegramPlan(version:SelectionVersion){
    const heads=flows({action:'list'}) as import('../lib/flows/model').Head[];
    if(!heads.some(h=>h.version.id===version.id&&h.version.revision===version.revision))throw 'stale';
    const plan=telegramPath(flows({action:'read',version}) as import('../lib/flows/model').Flow);
    if(!plan)throw 'stale';
    return plan;
  }
  const tgInstruction='В Telegram полистай чаты без поиска, найди Алексея Новикова и отправь ему голосовое «Привет, я Мика и меня сильно прокачали»';
  let noteText = 'Привет, я Мика и меня сильно прокачали';
  if (params.has('noskills')) mockSkills = [];
  if (params.has('nosuggest')) skillOffers = false;
  document.body.style.background =
    'radial-gradient(760px 520px at 16% 108%,#51308f 0,transparent 62%),radial-gradient(700px 520px at 88% 104%,#b0437f 0,transparent 60%),radial-gradient(900px 500px at 60% -10%,#16436e 0,transparent 62%),linear-gradient(#0c0f1c,#131022)';
  let state = 'idle';
  let order = { task_id: 71, seq: 1, epoch: 1, title: 'Пролистать чаты Telegram', phase: 'doing', step_id: 2, windows: 1, focus: true };
  let lang = params.get('lang') === 'en' ? 'en' : 'ru';
  const days=dayFixture(params.has('day'),lang==='en');
  let theme = params.get('theme') ?? 'violet';
  let accent = params.get('accent') ? `#${params.get('accent')!.replace('#', '').toLowerCase()}` : '';
  // Before the first-run screen is passed the name follows the language.
  let name = lang === 'en' && params.has('welcome') ? 'Mika' : 'Мика';
  // Her character (decision 0051): `&noown` starts with no own characters, `&adult` with the adult mode on.
  const READY_PERSONAS = ['caring', 'cheerful', 'calm', 'bold', 'business', 'sarcastic', 'sleepy'];
  const READY_PERSONA_NAMES = ['заботливая', 'весёлая', 'спокойная', 'дерзкая', 'деловая', 'ехидная', 'сонная'];
  let persona = 'caring';
  let ownPersonas = params.has('noown')
    ? []
    : [
        { name: 'Котёнок', prompt: 'Мурлычешь, ласкаешься и называешь пользователя хозяином. Иногда отвлекаешься на солнечный зайчик.' },
        { name: 'Капитан', prompt: 'Говоришь как старый морской волк: «полный вперёд», «свистать всех наверх». Задачи называешь курсом.' },
      ];
  let adultMode = params.has('adult');
  const personaView = () => ({
    choice: persona,
    ready: READY_PERSONAS,
    custom: ownPersonas.map((p) => ({ ...p })),
    adult: adultMode,
    max_custom: 10,
    max_name: 32,
    max_prompt: 1000,
  });
  // The list of conversations (decision 0052): the open one is empty, one is pinned, one is old.
  // `&noconv` starts with only the open one.
  type MockAttachment = { kind: 'image' | 'text'; name: string };
  type MockConversation = {
    id: string;
    title: string;
    updated: number;
    pinned: boolean;
    history: { role: string; text: string; attachments?: MockAttachment[] }[];
  };
  const ago = (days: number, hours = 0) => Date.now() - days * 86_400_000 - hours * 3_600_000;
  let conversations: MockConversation[] = [
    scenario === 'attach'
      ? {
          id: 'c-now',
          title: 'Что не так на скриншоте?',
          updated: ago(0),
          pinned: false,
          history: [
            {
              role: 'user',
              text: 'Что не так на скриншоте? Лог сборки тоже приложила',
              attachments: [
                { kind: 'image', name: 'ошибка сборки.png' },
                { kind: 'text', name: 'build.log' },
              ],
            },
            { role: 'assistant', text: 'В логе ошибка в `main.rs`, строка 42: функция ждёт `&str`, а получает `String`. На скриншоте та же строка подчёркнута красным.' },
            { role: 'user', text: '', attachments: [{ kind: 'image', name: 'после правки.jpg' }] },
            { role: 'assistant', text: 'Теперь сборка зелёная.' },
          ],
        }
      : { id: 'c-now', title: '', updated: ago(0), pinned: false, history: [] },
    ...(params.has('noconv')
      ? []
      : [
          {
            id: 'c-cat',
            title: 'Как зовут моего кота?',
            updated: ago(0, 3),
            pinned: false,
            history: [
              { role: 'user', text: 'Как зовут моего кота?' },
              { role: 'assistant', text: 'Барсик. Ты говорил, что он любит спать на клавиатуре.' },
            ],
          },
          {
            id: 'c-trip',
            title: 'Поездка в Казань',
            updated: ago(6),
            pinned: true,
            history: [
              { role: 'user', text: 'Составь план поездки в Казань на выходные' },
              { role: 'assistant', text: 'Суббота: Кремль и улица Баумана. Воскресенье: Старо-Татарская слобода и чак-чак.' },
            ],
          },
          {
            id: 'main',
            title: 'Почему небо голубое и что такое рэлеевс…',
            updated: ago(45),
            pinned: false,
            history: [{ role: 'user', text: 'Почему небо голубое и что такое рэлеевское рассеяние?' }],
          },
        ]),
  ];
  let openConversation = 'c-now';
  // Files waiting under the field (decision 0053).
  type MockFile = MockAttachment & { id: number; cut: boolean };
  let mockFiles: MockFile[] =
    scenario === 'attach'
      ? [
          { id: 1, kind: 'image', name: 'скриншот ошибки.png', cut: false },
          { id: 2, kind: 'text', name: 'журнал сборки за неделю.log', cut: true },
        ]
      : [];
  let mockFileId = 10;
  let mockPictureSent = false;
  const attachViewOf = (refused: string[] = []) => ({
    items: mockFiles.map((f) => ({ ...f })),
    refused,
    hint: !mockPictureSent && mockFiles.some((f) => f.kind === 'image'),
  });
  const mockAttach = (adds: (MockAttachment & { cut?: boolean })[]) => {
    const refused: string[] = [];
    for (const a of adds) {
      if (mockFiles.length >= 5) {
        refused.push(`В сообщении не больше 5 вложений: «${a.name}» не прикреплён.`);
      } else if (a.name.endsWith('.exe')) {
        refused.push(`«${a.name}» не прикреплён: такие файлы не читаю. Подходят картинки, текст, код, PDF, DOCX и XLSX.`);
      } else {
        mockFiles.push({ id: ++mockFileId, kind: a.kind, name: a.name, cut: a.cut === true });
      }
    }
    return attachViewOf(refused);
  };
  let keepDays = 30;
  const conversationsView = () => ({
    current: openConversation,
    items: [...conversations]
      .sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updated - a.updated)
      .map((c) => ({
        id: c.id,
        title: c.title,
        created_at: new Date(c.updated).toISOString(),
        updated_at: new Date(c.updated).toISOString(),
        pinned: c.pinned,
        messages: c.history.length,
      })),
  });
  const findConversation = (id: unknown) => conversations.find((c) => c.id === id);
  const newMockConversation = () => {
    const id = `c-${Date.now()}`;
    // As in Rust: the new one takes the place of the empty ones left behind.
    conversations = conversations.filter((c) => c.pinned || c.title !== '' || c.history.length > 0);
    conversations.push({ id, title: '', updated: Date.now(), pinned: false, history: [] });
    openConversation = id;
  };
  const foldName = (s: string) => s.trim().toLowerCase().replace(/ё/g, 'е');
  const findOwn = (n: string) => ownPersonas.find((p) => foldName(p.name) === foldName(n));
  let inIsland = !params.has('narrow');
  let onDesktop = false;
  const hasModel = params.has('model') || params.has('vrm');
  const avatarModels = hasModel
    ? [{ id: MOCK_MODEL_ID, title: 'Пробная модель', author: 'Автор модели', license: mockProfile('').license, spec: '1.0', size_bytes: 12_400_000, has_stills: !params.has('nostills') }]
    : [];
  const avatarProfiles = new Map(avatarModels.map((m) => [m.id, mockProfile(m.title)]));
  const avatarStills = new Map<string, { name: string; png_base64: string }[]>();
  let activeModel = hasModel ? MOCK_MODEL_ID : '';
  const modelChanged = () => emit('mika://ui', { action: 'avatar_model_changed' });
  // `&persona=bold` moves her in the manner of that character (decision 0055).
  let look = { pose: params.get('pose') ?? 'relaxed', scale: 1, frame: params.get('frame') ?? 'full', idle_actions: true, motion_percent: 100, idle_motion: '', persona: params.get('persona') ?? 'caring' };
  // `&window` starts the preview as an ordinary window.
  let onboarded=!params.has('welcome');
  let windowed = params.has('window');
  const mockLlm = {
    kind: 'openai',
    base_url: params.has('reasoning') ? 'https://api.openai.com/v1' : 'https://routerai.ru/api/v1',
    default_base_url: 'https://api.openai.com/v1',
    model: params.has('reasoning') ? 'gpt-6-luna' : 'mistralai/mistral-nemo',
    has_key: !params.has('nokey'),
    reasoning_effort: null as string | null,
  };
  const ffmpeg = {
    downloaded: params.has('ffmpeg_dl'),
    inPath: params.has('ffmpeg'),
    setting: params.has('ffmpeg_bad') ? String.raw`D:\Tools\ffmpeg` : '',
    downloading: false,
  };
  // The companion in games (decision 0054): `&companion` has it on.
  const companion = { enabled: params.has('companion'), every_s: 60, max_per_hour: 40 };
  const research = { folder: '', model: '', searches: 5, pages: 8, minutes: 5, tokens: params.has('research_high') ? 150_000 : 50_000 };
  const researchView = () => ({
    folder: research.folder,
    folder_shown: research.folder || RESEARCH_FOLDER,
    folder_default: RESEARCH_FOLDER,
    model: research.model,
    model_shown: research.model || RESEARCH_MODEL,
    max_searches: research.searches,
    max_pages: research.pages,
    max_minutes: research.minutes,
    max_tokens: research.tokens,
    llm_calls: research.pages + 2,
    high_tokens: research.tokens > 100_000,
    high_folder: /^c:\\(windows|program files)/i.test(research.folder),
  });
  const ffmpegView = () => {
    const source = ffmpeg.inPath ? 'path' : ffmpeg.downloaded ? 'downloaded' : null;
    return {
      found: source !== null,
      source,
      path:
        source === 'path'
          ? String.raw`C:\Tools\ffmpeg\bin\ffmpeg.exe`
          : source === 'downloaded'
            ? String.raw`C:\Users\me\AppData\Local\Mika\ffmpeg\ffmpeg.exe`
            : '',
      version: source === 'path' ? '7.1-full_build-www.gyan.dev' : source === 'downloaded' ? 'n9.0.2-39-g7adfbe40dc-20261031' : '',
      gpl: source !== null && params.has('ffmpeg_gpl'),
      setting: ffmpeg.setting,
      setting_invalid: ffmpeg.setting !== '',
      downloaded: ffmpeg.downloaded,
      downloading: ffmpeg.downloading,
      bytes: ffmpeg.downloaded ? 205_000_000 : 0,
      download_mb: 161,
    };
  };
  const evening = { enabled: params.has('evening'), time: '21:00' };
  const costs = {
    enabled: true,
    empty: params.has('costs_empty'),
    dayLimit: params.has('costs_empty') ? 0 : 100,
    monthLimit: params.has('costs_empty') ? 0 : 2000,
    currency: 'RUB',
    currencySaved: false,
    pauseUnattended: true,
    manual: [] as MockPrice[],
    pricesAt: params.has('costs_empty') ? null : '14.11 09:12',
  };
  const costsView = () => {
    const over = params.has('costs_over');
    const local = params.has('costs_free');
    const ollama = (requests: number, units: string, blind: number) =>
      usageLine('chat', 'qwen3:8b', requests, units, null, { provider: 'localhost:11434', free: true, blind, price: 'none' });
    const today = costs.empty
      ? []
      : local
        ? [ollama(64, '212 тыс. токенов', 1)]
        : over
        ? [
            usageLine('chat', 'google/gemma-4-26b-a4b-it', 612, '2,4 млн токенов', 91.4),
            usageLine('speech', 'fish-audio/drama-3', 150, '10,8 тыс. знаков', 11.6),
            usageLine('transcription', 'qwen/qwen3-asr-0.6b', 31, '24 мин 40 с', 1.2),
          ]
        : [
            usageLine('chat', 'google/gemma-4-26b-a4b-it', 84, '310 тыс. токенов', 9.1),
            usageLine('speech', 'fish-audio/drama-3', 41, '2,9 тыс. знаков', 3.1),
            usageLine('transcription', 'qwen/qwen3-asr-0.6b', 6, '4 мин 10 с', 0.2),
          ];
    const month = costs.empty
      ? []
      : local
        ? [ollama(1480, '5,1 млн токенов', 3)]
        : over
        ? [
            usageLine('chat', 'google/gemma-4-26b-a4b-it', 9480, '37,2 млн токенов', 1398),
            usageLine('speech', 'fish-audio/drama-3', 2540, '183 тыс. знаков', 196.4),
            usageLine('transcription', 'qwen/qwen3-asr-0.6b', 610, '8 ч 05 мин', 24.24),
            usageLine('image', 'openai/gpt-image-1', 5, '5 шт.', 21.36),
          ]
        : [
            usageLine('chat', 'google/gemma-4-26b-a4b-it', 1955, '7,2 млн токенов', 211.82),
            usageLine('speech', 'fish-audio/drama-3', 954, '67,5 тыс. знаков', 72.16),
            usageLine('image', 'openai/gpt-image-1', 5, '5 шт.', 21.36),
            usageLine('transcription', 'qwen/qwen3-asr-0.6b', 140, '1 ч 37 мин', 4.66),
          ];
    if (params.has('costs_noprice') && !costs.empty) {
      for (const lines of [today, month]) {
        lines.push(
          usageLine('vision', 'openai/gpt-4o', 9, '148 тыс. токенов', null, {
            provider: 'api.openai.com',
            cost: [{ currency: 'USD', cost: 0.42, text: moneyText(0.42, 'USD') }],
          }),
          usageLine('transcription', 'whisper-1', 3, '3 мин 05 с', null, { provider: 'api.openai.com', unpriced: 3, seconds: 185, price: 'none' }),
          usageLine('chat', 'mistralai/mistral-nemo', 2, 'токены не сообщены', null, { blind: 2 }),
        );
      }
    }
    // A price of the user's own: the calls that waited for it get their money, as after a repricing.
    for (const l of [...today, ...month]) {
      const own = costs.manual.find((p) => p.provider === l.provider && p.model === l.model);
      if (!own) continue;
      l.price = 'manual';
      if (l.unpriced > 0 && own.per_minute > 0) {
        const cost = Math.round((l.seconds / 60) * own.per_minute * 100) / 100;
        l.cost = [{ currency: own.currency, cost, text: moneyText(cost, own.currency) }];
        l.unpriced = 0;
      }
    }
    const day = '2026-11-14';
    const reports = { today: costReport(today, day, day, costs.currency), month: costReport(month, '2026-11-01', day, costs.currency) };
    // Only money in the main currency counts against the limits.
    const spent = (r: { totals: { currency: string; cost: number }[] }) => r.totals.find((m) => m.currency === costs.currency)?.cost ?? 0;
    const share = (value: number, limit: number) => (limit > 0 ? Math.round((value / limit) * 100) : 0);
    const text = (value: number, limit: number) =>
      limit > 0 ? `${moneyText(value, costs.currency)} из ${moneyText(limit, costs.currency)}` : moneyText(value, costs.currency);
    const [daySpent, monthSpent] = [spent(reports.today), spent(reports.month)];
    return {
      enabled: costs.enabled,
      currency: costs.currency,
      currency_saved: costs.currencySaved,
      currency_assumed: false,
      day_limit: costs.dayLimit,
      month_limit: costs.monthLimit,
      pause_unattended: costs.pauseUnattended,
      // The month goes before the day: it holds longer.
      paused:
        costs.enabled && costs.pauseUnattended
          ? costs.monthLimit > 0 && monthSpent >= costs.monthLimit
            ? 'month'
            : costs.dayLimit > 0 && daySpent >= costs.dayLimit
              ? 'day'
              : null
          : null,
      budget: {
        currency: costs.currency,
        day_spent: daySpent,
        day_limit: costs.dayLimit,
        day_share: share(daySpent, costs.dayLimit),
        month_spent: monthSpent,
        month_limit: costs.monthLimit,
        month_share: share(monthSpent, costs.monthLimit),
        day_text: text(daySpent, costs.dayLimit),
        month_text: text(monthSpent, costs.monthLimit),
      },
      ...reports,
      manual: costs.manual,
      prices_at: costs.pricesAt,
    };
  };
  let linkedPhase = params.has('linked') ? 'ready' : 'idle';
  let savedLogin = params.has('savedLogin');
  const personalState = () => ({
    phase: linkedPhase, reason: null, remembered: savedLogin, qr: null,
    account: linkedPhase === 'ready' ? '@demo_account' : null,
  });
  const tg = { voice_in: params.has('tgvoice') || params.has('tgvoice_in'), voice_reply: params.has('tgvoice') };
  const tgView = () => ({
    enabled: true,
    user_id: 123456789,
    has_token: true,
    status: 'on',
    voice_in: tg.voice_in,
    voice_reply: tg.voice_reply,
    stt_ready: !params.has('nostt'),
    tts_ready: params.has('cloud') || params.has('drama'),
    ffmpeg_found: ffmpeg.inPath || ffmpeg.downloaded,
    voice_max_s: 120,
  });
  const hk = { custom: {} as Record<string, string>, dictation: params.has('dictation'), screenAsk: params.has('screen_ask') };
  const HOTKEY_DEFAULTS: [string, string][] = [
    ['chat', 'Ctrl+Alt+M'],
    ['listen', 'Ctrl+Alt+K'],
    ['selection', 'Ctrl+Alt+X'],
    ['dictation', 'Ctrl+Alt+D'],
    ['screen_ask', 'Ctrl+Alt+Q'],
  ];
  const hotkeyStatus = (id: string) => {
    // With `&needs` the master switches «Микрофон» and «Экран» count: a hotkey waits for its own.
    const waits = (master: string) => params.has('needs') && !params.has(master);
    if (id === 'dictation') return !hk.dictation ? 'off' : waits('mic') ? 'needs' : params.has('hk_taken') ? 'taken' : 'on';
    if (id === 'screen_ask') return !hk.screenAsk ? 'off' : waits('screen') ? 'needs' : 'on';
    return 'on';
  };
  const hotkeysView = () => ({
    desktop_stop: !params.has('no_stop'),
    hotkeys: HOTKEY_DEFAULTS.map(([id, combo]) => ({ id, combo: hk.custom[id] ?? combo, custom: id in hk.custom, status: hotkeyStatus(id) })),
    dictation: hk.dictation,
    screen_ask: hk.screenAsk,
    microphone: params.has('mic'),
    screen: params.has('screen'),
    stt_model: !params.has('nostt'),
  });
  const SCREEN_ASK_WINDOW = { app: 'excel.exe', title: 'Отчёт за октябрь.xlsx — Excel', width: 1600, height: 900 };
  // A fake window: a title bar and a table with one red cell.
  const SCREEN_ASK_PICTURE =
    '<svg xmlns="http://www.w3.org/2000/svg" width="320" height="180"><rect width="320" height="180" fill="#f4f5f7"/>' +
    '<rect width="320" height="22" fill="#1d6f42"/><circle cx="304" cy="11" r="4" fill="#fff"/>' +
    [0, 1, 2, 3, 4]
      .flatMap((r) =>
        [0, 1, 2, 3].map((c) => {
          const fill = r === 0 ? '#d9e2ec' : r === 3 && c === 2 ? '#f28b82' : '#fff';
          return `<rect x="${10 + c * 76}" y="${34 + r * 28}" width="72" height="24" fill="${fill}" stroke="#c5cbd3"/>`;
        }),
      )
      .join('') +
    '</svg>';
  /** The question about the picture reaches the chat, then her answer. */
  const screenAskReply = async (question: string) => {
    send({ type: 'user_text', text: `Вопрос про окно программы ${SCREEN_ASK_WINDOW.app}: ${question.trim() || 'объясни, что на экране'}` });
    setState('thinking');
    await wait(900);
    await say(
      'Это таблица Excel с отчётом за октябрь: продажи по неделям и итог внизу. Красная ячейка в третьей строке значит, что неделя не добрала до плана. Остальные недели в норме, итог за месяц выше плана.',
    );
    setState('idle');
  };
  // Scenarios by event and what she is watching for, as the extensions page gets them.
  const nowS = Math.floor(Date.now() / 1000);
  const today = new Date().toISOString().slice(0, 10);
  const events = {
    enabled: !params.has('events_off'),
    max_per_hour: 12,
    triggers: params.has('noevents')
      ? []
      : [
          {
            id: 3,
            name: 'Наушники',
            event: 'audio_connected',
            filter: 'sony',
            idle_min: 0,
            action: { kind: 'command', text: 'музыка' },
            enabled: true,
            cooldown_s: 60,
            max_per_day: 20,
            fired_at: nowS - 1500,
            fired_day: today,
            fired_count: 2,
            fired_today: 2,
            command_missing: false,
            command_changed: false,
            command_text: 'Включи плеер и поставь громкость на 30.\nЕсли плеер уже играет, ничего не трогай.',
          },
          {
            id: 4,
            name: 'После игры',
            event: 'app_closed',
            filter: 'game.exe',
            idle_min: 0,
            action: { kind: 'instruction', text: 'Верни громкость на 40 и включи уведомления' },
            enabled: false,
            cooldown_s: 300,
            max_per_day: 20,
            fired_at: 0,
            fired_day: '',
            fired_count: 0,
            fired_today: 0,
            command_missing: false,
            command_changed: false,
          },
          {
            id: 5,
            name: 'Вернулся',
            event: 'user_back',
            filter: '',
            idle_min: 15,
            action: { kind: 'command', text: 'сводка' },
            enabled: true,
            cooldown_s: 7200,
            max_per_day: 5,
            fired_at: 0,
            fired_day: '',
            fired_count: 0,
            fired_today: 0,
            command_missing: true,
            command_changed: false,
          },
        ],
    waits: params.has('noevents')
      ? []
      : [
          { id: 1, kind: 'file_ready', what: 'ubuntu.iso', since: nowS - 600, until: nowS + 3000 },
          { id: 2, kind: 'process_exits', what: 'cargo.exe', since: nowS - 120, until: nowS + 3470 },
        ],
  };
  // Background jobs, as the job board keeps them. Every change goes to the page as `bg_job_updated`.
  const jobs = new Map<number, MockJob>();
  /** What a folder job has done so far: shown when it is stopped halfway. */
  const partial = new Map<number, { text: string; data: unknown }>();
  const jobRows=new Map<number,unknown[]>();
  let pinMode='back';
  const pinActs:string[]=[];
  if(params.get('view')==='desk'){
    Object.assign(window,{pinActs});
    window.addEventListener('mika-desk-test',e=>{
      pinMode=(e as CustomEvent).detail;
      void emit('mika://desk-refresh',{});
    });
  }
  const fieldJob=params.get('runFixture');
  let signalLost=false;
  function tracked(job:MockJob) {
    const mark={...job.mark,run:'dev-'+job.id,seq:(jobs.get(job.id)?.mark?.seq ?? 0)+1,updated_ms:Date.now()};
    const rows=jobRows.get(job.id)??[];
    rows.push({seq:mark.seq,updated_ms:mark.updated_ms,state:job.state,share:job.share,counts:mark.counts});
    jobRows.set(job.id,rows);
    return {...job,mark};
  }
  if(fieldJob) {
    const run:MockJob={id:21,kind:'av_folder',state:'running',live:false,title:params.get('lang')==='en'?'Check media':'Проверка материалов',note:params.has('parallel')?'Festival.mov':'SECRET.mov',share:97,
      mark:{run:'dev-21',seq:1,updated_ms:Date.now(),counts:{passed:47,failed:0,total:48}}};
    jobs.set(21,tracked(run));
    window.addEventListener('mika-job-test', e=>{
      const cmd=(e as CustomEvent).detail;
      const send=(job:MockJob)=>void emit('mika://event',{type:'bg_job_updated',job});
      if(cmd==='gap'){
        signalLost=true;
        jobs.set(21,tracked(run));
        const step=tracked({...run,share:99});
        jobs.set(21,step);
        send(step);
      } else if(cmd==='complete'){
        signalLost=false;
        const failed=Number(fieldJob==='partial');
        const step=tracked({...run,state:'done',share:100,note:undefined,mark:{...run.mark!,counts:{passed:48-failed,failed,total:48}}});
        jobs.set(21,step);
        send(step);
      } else if(cmd==='late-error'){
        send({...run,state:'failed'});
      } else {
        quiet=cmd==='call';
        void emit('mika://ui',{action:'settings_changed'});
      }
    });
  }
  const putJob = (input: MockJob) => {
    const job=tracked(input);
    jobs.set(job.id, job);
    emit('mika://event', { type: 'bg_job_updated', job });
    return job;
  };
  /** The job in its last state: the note of the work goes away, the outcome comes. */
  const endJob = (job: MockJob, state: MockJob['state'], outcome: { text?: string; data?: unknown }) => {
    const next: MockJob = { ...job, ...outcome, state };
    delete next.note;
    return putJob(next);
  };
  /** A recording ends well when it is stopped: the file is saved and she says so. */
  const saveRecording = async (id: number) => {
    const job = jobs.get(id);
    if (!job || job.state !== 'running') return;
    putJob({ ...job, state: 'stopping', note: 'сохраняю запись…' });
    await wait(600);
    endJob({ ...job, share: 100 }, 'done', {
      text: `Запись сохранена: ${REC_FILE}, 17,5 МБ, 2:15. Запись 1 раз вставала на паузу из-за окна из слепой зоны: эти места в файл не попали.`,
      data: { kind: 'av_files', files: [{ path: REC_FILE, bytes: 18_400_000, duration_s: 135 }] },
    });
    emit('mika://event', { type: 'remark', kind: 'job', text: `Готово: ${job.title}` });
  };
  // The journal: rows newest first, and what the journal commands answer with.
  const journal = {
    rows: scenario === 'journal' && params.has('journal_empty') ? [] : journalRows(),
    lastSeq: 120,
    level: 'info',
    content: false,
    keepDays: 14,
    keepFiles: 5,
    crashed: scenario === 'journal' && !params.has('journal_empty'),
  };
  const journalWrite = (level: MockRow['level'], category: string, message: string) => {
    journal.lastSeq += 1;
    journal.rows.unshift({ seq: journal.lastSeq, t: journalStamp(Date.now()), level, category, message });
  };
  const journalView = () => {
    const bytes = journal.rows.reduce((n, r) => n + r.message.length + 48, 0);
    return {
      level: journal.level,
      content: journal.content,
      keep_days: journal.keepDays,
      keep_files: journal.keepFiles,
      dir: String.raw`C:\Users\me\AppData\Local\Mika\logs`,
      // Two earlier files of five megabytes each, unless the journal was cleared.
      size_bytes: journal.rows.length > 200 ? bytes + 2 * 5_242_880 : bytes,
      files: journal.rows.length > 200 ? 3 : 1,
      oldest: journal.rows.length > 0 ? journal.rows[journal.rows.length - 1].t : null,
      crashed: journal.crashed,
    };
  };
  /** The rows a query asks for, newest first; the page mark is the place in the list. */
  const journalRead = (query: Record<string, unknown> | null) => {
    const levels = (query?.levels ?? []) as string[];
    const categories = (query?.categories ?? []) as string[];
    const text = String(query?.text ?? '').toLowerCase();
    const found = journal.rows.filter(
      (r) => (levels.length === 0 || levels.includes(r.level)) && (categories.length === 0 || categories.includes(r.category)) && r.message.toLowerCase().includes(text),
    );
    const from = query?.before ? Number(query.before) : 0;
    const limit = Math.min(500, Number(query?.limit) || 100);
    return { rows: structuredClone(found.slice(from, from + limit)), next: from + limit < found.length ? String(from + limit) : null };
  };
  // The app goes on working while the page is looked at.
  if (scenario === 'journal' && !params.has('journal_empty')) {
    let beat = 0;
    setInterval(() => {
      const [level, category, message] = JOURNAL_SAMPLES[beat % 7];
      journalWrite(level, category, message);
      beat += 1;
    }, 3000);
  }
  // The recording of scenario `rec` started before the page came up: the page learns of it from `bg_jobs_list`.
  if (scenario === 'rec') {
    jobs.set(5, { id: 5, kind: 'screen_record', title: REC_TITLE, state: 'running', live: true, share: 0, note: '0:02 из 30:00' });
  }
  let inboxSources = params.has('inbox') ? [
    { provider: 'telegram', task_id: 7, serial: 3 },
    { provider: 'outlook', task_id: 7, serial: 4 },
  ] : [];
  let staleFlow = params.has('flowstale');
  const code = codeFixture(params);
  const parallel = params.has('parallel')?simultaneous(params.get('lang')==='en'):null;
  let projectKey = 0;
  let projectMetadata: unknown = null;
  let lastEscape = -Infinity, stopped = 0, stepAt = 0;
  let lab = { key: 0, phase: 'idle', count: 0, stopped_at: null as number | null, escaped: false, synthetic_ignored: false, reply_denied: false, shared: false };
  // Headless fixture only. The production window never intercepts Esc in JS.
  if (scenario === 'control-lab') window.addEventListener('keydown', (e) => {
    if (!['scrolling', 'paused'].includes(lab.phase) || e.repeat) return;
    if (lab.shared) lab.phase = 'paused';
    if (e.key !== 'Escape') return;
    const now = performance.now();
    if (now - lastEscape <= 600) {
      stopped = now;
      lab.stopped_at = lab.count;
      lab.escaped = true;
      lab.phase = 'waiting';
      lastEscape = -Infinity;
    } else lastEscape = now;
  });
  const flowSources = params.has('emptyflows') ? [] : [
    ['instruction', 'Рабочий режим', 'ready', []],
    ['skill', 'Подготовить рабочее место', 'ready', ['open_app', 'volume']],
    ['instruction', 'Встреча', 'conflict', []],
    ['skill', 'Встреча!', 'conflict', ['get_time']],
    ['skill', 'Старый модуль', 'unavailable', [null]],
    ['history', '', 'ready', ['open_app', 'get_time']],
    ['history', '', 'ready', ['open_app', 'volume']],
  ].map(([kind, name, state, steps], i) => ({
    kind, name, state, linked: params.has('linkedproblem') && (i === 3 || i === 4), revision: 1, source_no: i + 1,
    captured_at: kind === 'history' ? 1798452000000 - i * 240000 : null,
    version_key: 'source' + i, parameter_count: i === 1 ? 1 : 0,
    steps: (steps as (string | null)[]).map((tool,n) => ({ tool, parameters: i === 1 && n === 0 ? [1] : [] })),
  }));
  let cloudBlocked = false;
  let grant = params.has('grant');
  let mode: 'minimum' | 'step_by_step' | 'allow_all' = params.has('allowAll') ? 'allow_all' : params.has('askEach') ? 'step_by_step' : 'minimum';
  const routes = { chat: 'openai · https://model.test', speech: 'Синтез речи · https://voice.test' };
  let trusted = mode === 'minimum' && params.has('trusted');
  const cloudStatus = () => ({
    blocked: cloudBlocked, declined: 0, mode,
    trusted: trusted ? routes : null,
    grants: grant ? [{ provider: 'openai · https://model.test', source: 'документ «Отчёт»', kind: 'text' }] : [],
  });
  const askForTransfer = () => {
    const assessment = {
      permission: 'cloud', level: 'medium', summary: 'Разрешить передачу модели?',
      target: 'openai · https://model.test\nТекст · документ «Отчёт»',
      reason: 'Только этот источник и тип данных. Разрешение на управление компьютером запрашивается отдельно.',
      scope: '',
    };
    setState('awaiting_confirm');
    send({ type: 'confirm_requested', id: 3, tool: 'cloud_disclosure', assessment, allow_always: false, timeout_s: 60 });
  };
  if(scenario==='home'){
    window.addEventListener('mika-home-test',e=>{
      if((e as CustomEvent).detail==='incoming') askForTransfer();
      else void emit('mika://ui',{action:'voice_draft',text:'проверку'});
    });
  }
  const savedRecipes:import('../lib/selection').Recipe[]=[];
  let spellings: { heard: string; written: string }[] = [];
  mockWindows('island');
  mockIPC(
    (cmd, args) => {
      const a = (args ?? {}) as Record<string, unknown>;
      switch (cmd) {
        case 'get_paused':
          return false;
        case 'get_sleeping':
          return false;
        case 'set_quick_commands':
          return null;
        case 'inbox_attention':return;
        case 'inbox_review':return mailReview(a.request as import('../lib/widgets/inbox').InboxRequest,quiet);
        case 'inbox_original':return mailReview({action:'status'},quiet)?.view.rows.find(r=>r.id===a.id)?.text??'';
        case 'load_widget':return chart(a.request as import('../lib/widgets/load').Measurement,quiet);
        case 'music_sessions':return mixer.read();
        case 'music_action':{
          if(mixer.change(a as Parameters<typeof mixer.change>[0])){
            quiet=true;
            void emit('mika://ui',{action:'settings_changed'});
          }
          return null;
        }
        case 'reference_widget':return reference(a as Parameters<typeof reference>[0]);
        case 'desk_profile':return places.settings(a.request as import('../lib/widgets/places').Setting,quiet);
        case 'desk_places':return places.request(a.request as import('../lib/widgets/places').Action,quiet);
        case 'day_widget':
          if(quiet)throw 'busy';
          return days(a.action as import('../lib/widgets/day').DayAction,Number(a.buffer??5));
        case 'selection_recipes':{
          if (a.name) savedRecipes.push({id:savedRecipes.length+1, name:String(a.name), operation:a.operation as import('../lib/selection').Transform});
          return savedRecipes;
        }
        case 'selection_action': {
          selectionTicket=null;
          const version=a.version as SelectionVersion|undefined;
          const plan=version?selectionPlan(version):null;
          const id=String(a.id);
          if(!version&&id!=='81'&&!String(a.action).startsWith('skill/'))throw new Error('Выделение изменилось.');
          const local=a.action==='compact_local'||String(a.action).startsWith('skill/');
          if(a.action==='explain'){
            send({ type:'assistant_text', text:'Это просьба прислать акт.' });
            return null;
          }
          const loss=params.has('loss')&&a.action==='shorter';
          const text=version?(loss?'Всего 444 ₽.':'Сейчас сумма 12 345 ₽.'):local?'Текст без пробелов.':'Пришлите акт за октябрь до пятницы.';
          const handle=!loss&&(!plan||!!plan.apply)?String(++selectionSerial):null;
          if(handle)selectionTicket={id,handle,version};
          return {text,preview_id:handle,can_replace:!!handle,local,facts_changed:loss};
        }
        case 'selection_paste': {
          if(!selectionTicket||selectionTicket.id!==a.id||selectionTicket.handle!==a.preview||quiet)throw new Error('stale');
          const {version}=selectionTicket;
          selectionTicket=null;
          if(version)selectionPlan(version);
          if (params.has('changed')) throw new Error('Выделение изменилось. Выдели текст заново.');
          return null;
        }
        case 'selection_clear':
          if(selectionTicket?.id===a.id)selectionTicket=null;
          return null;
        case 'order_snapshot':return quiet?null:parallel?.snapshot()??{seq:0,orders:[]};
        case 'task_route':return quiet?null:parallel?.select(a)??null;
        case 'active_orders':
          return [];
        case 'order_action': {
          if(parallel)return parallel.act(a);
          if (scenario !== 'control' || order.task_id !== a.taskId || order.phase === 'stopped') return false;
          if (order.epoch !== a.epoch && !(a.action === 'cancel' && order.phase === 'paused' && Number(a.epoch)+1 === order.epoch)) return false;
          if (a.action === 'resume' && (params.has('changed') || order.phase !== 'paused')) return false;
          const phase = a.action === 'cancel' ? 'stopped' : a.action === 'pause' ? 'paused' : 'checking';
          order = { ...order, seq: order.seq + 1, epoch: order.epoch + 1, phase,
                   windows: phase === 'stopped' ? 0 : 1, focus: phase !== 'stopped' };
          void emit('mika://event', { type: 'order_updated', order });
          if (phase === 'stopped') void emit('mika://event', { type: 'state_changed', to: 'idle' });
          return true;
        }
        case 'get_state':
          return state;
        case 'mic_profile': return { quiet, home: homeInput };
        case 'mic_preference': {
          if (a.action === 'remember') homeInput = {name:String(a.name),source:'settings'};
          if (a.action === 'forget') homeInput = null;
          if (a.action === 'quiet' || a.action === 'resume') quiet = a.action === 'quiet';
          if(a.action==='resume')mixer.resume();
          if (a.action === 'explain' || a.action === 'home') {
            micSeq++;
            micState = 'point';
            void micChanged();
          }
          return true;
        }
        case 'mic_hint': return a.revision === micSeq && micState === 'point';
        case 'mic_lesson':
          return micState ? { revision:micSeq, allowed:true, action:micState, devices:['Headset','USB Audio'],
            selected:micInput, target:'USB Audio', quiet, home:homeInput, levels:micState === 'verified' ?
              Array.from({length:40},(_,i)=>Math.round(28+31*Math.sin(i*.8)**2+20*Math.cos(i*.2))) : [] } : null;
        case 'mic_action': {
          if (micSeq !== a.revision) return false;
          const id = ++micSeq;
          if (a.action === 'close') micState = '';
          if (a.action === 'choose') {micInput=String(a.name);micState='ready';}
          if (a.action === 'refresh') micState='point';
          if (a.action === 'next' || a.action === 'retry') {
            micState='measure';
            micInput='USB Audio';
            setTimeout(()=>{
              if (micSeq===id) {micState=params.has('flat')?'no_signal':'verified';micSeq++;void micChanged();}
            },550);
          }
          void micChanged();
          return true;
        }
        case 'target_grid_frame': {
          const mode = params.get('mode') || 'grid';
          const display = { id: 2, x: -1920, y: 0, w: 1920, h: 1080, scale: 1.5, generation: 15 };
          const tags = mode === 'fragment' ? [{ n: 1, x: -1540, y: 100, w: 900, h: 450 }]
            : mode === 'scroll' ? [{n:1,x:-1710,y:150,w:600,h:720},{n:2,x:-1080,y:150,w:870,h:720}]
            : Array.from({ length: mode === 'numbers' || mode === 'fields' ? 4 : mode === 'arrow' ? 1 : 0 },
            (_, i) => ({ n: i + 1, x: -1630 + 218 * i, y: 270, w: 192, h: 68 }));
          return { display, mode, generation: 15, path: [...(params.get('path') || '')].map(Number),
            point: mode === 'point' ? { x: -1387, y: 780 } : null, tags };
        }
        case 'flow_starts':return flowStarts(a.request);
        case 'replay_verify':return replayTask({...a,action:'verify'});
        case 'replay_task':return replayTask(a.request);
        case 'flow_cancel':return null;
        case 'flow_execute':{
          const flow=flows({action:'read',version:a.version}) as import('../lib/flows/model').Flow;
          const valueInput=Object.values(a.answers as Record<string,string>)[0]??flow.params[0]?.preset??'';
          const values=valueInput.split(';').map(s=>Number(s.trim().replace(',','.')));
          const value=String(values?.reduce((left,right)=>left+right,0)??0);
          const result={ok:true,steps:[{address:'s1',version:a.version,data:{kind:'sum',count:values.length,value},success:true},
            {address:'s2',version:a.version,data:{kind:'shown'},success:true}]};
          return a.wait?wait(900).then(()=>result):result;
        }
        case 'flow_library':{
          const result=flows(a.request);
          if(['save','restore','delete'].includes((a.request as {action:string}).action))void emit('mika://ui',{action:'flow_changed'});
          return result;
        }
        case 'flow_dictate':return a.action==='start'?(params.has('telegramFixture')?tgInstruction:'Собери отчёт за март'):null;
        case 'demonstration':return demonstration(a.request);
        case 'personal_widgets':return personalWidgets(a.request);
        case 'widget_design':return fakeTrial(a.request);
        case 'widget_dictate':return a.action==='start'?{button:'journal'}:null;
        case 'widget_verify':return false;
        case 'widget_windows':
          return {available:!quiet,pixels:!params.has('noCrop'),windows:quiet?[]:[{token:813, title:'Тестовый рендер', process:'Studio.exe'}]};
        case 'widget_forget': return null;
        case 'widget_open':
          if (a.token!==813) throw Error('invalid choice');
          widgetEnabled=true; otherField=0; widgetIndex=0; widgetPoll=0;
          return 819;
        case 'widget_field': {
          const r=a.request as {action:string;number?:number};
          if (r.action==='stop') widgetEnabled=false;
          if (!widgetEnabled || quiet || a.task!==819) return {state:'stopped'};
          if (r.action==='choose') widgetIndex=r.number || 0;
          if (r.action==='add_numbers') { otherField=params.has('duplicate')&&widgetPoll?0:widgetIndex; widgetIndex=0; widgetPoll=0; }
          if (r.action==='numbers') { otherField=0; widgetIndex=0; widgetPoll=0; }
          if (r.action==='draw'||r.action==='add_draw') return {state:'drawing',data:15};
          if (!widgetIndex) return {state:'numbers',data:{display:2,generation:15,fields:['percent','percent','status']}};
          if (r.action==='sample') widgetPoll++;
          if(otherField&&((widgetIndex===3)!==(otherField===3)))return {state:'combined',data:{values:[{kind:'percent',amount:47},{kind:'status',amount:'running'}],missing:[]}};
          if (params.has('duplicate') && widgetPoll) return {state:'needs_field'};
          return {state:'reading',data:widgetIndex===3?{kind:'status',amount:'error'}:
            {kind:'percent',amount:widgetIndex===1 ? (widgetPoll===0?47:widgetPoll===1?48:100) : 12}};
        }
        case 'widget_fragment':
          window.dispatchEvent(new CustomEvent('mock-fragment', { detail: a }));
          return null;
        case 'target_grid_painted':
          return a.generation === 15;
        case 'telegram_open':{
          if(quiet)throw 'blocked';
          const version=a.version as SelectionVersion;
          telegramPlan(version);
          telegramTicket={id:String(++telegramSerial),version,spent:false};
          return telegramTicket.id;
        }
        case 'telegram_preview':{
          if(quiet||!telegramTicket||telegramTicket.id!==a.ticket||telegramTicket.spent)throw 'stale';
          const {version}=telegramTicket;
          if(!telegramPlan(version).send)throw 'input';
          if(a.original===tgInstruction)return {version,contact:'Алексея Новикова',phrase:'Привет, я Мика и меня сильно прокачали'};
          if(a.original==='В Телеграме без поиска найди Нину Орлову и отправь ей голосовое со словами Буду в семь.')
            return {version,contact:'Нину Орлову',phrase:'Буду в семь.'};
          throw 'input';
        }
        case 'telegram_close':
          if(telegramTicket?.id===a.ticket)telegramTicket=null;
          return null;
        case 'telegram_execute':return (async()=>{
          if(quiet||!telegramTicket||telegramTicket.id!==a.ticket||telegramTicket.spent)throw 'stale';
          const {version}=telegramTicket;
          const path=telegramPlan(version);
          const input=a.input as import('../lib/flows/telegram').Input;
          if(path.send?(input.kind!=='instruction'||input.original!==tgInstruction):
             path.voice?input.kind!=='draft':input.kind!=='find')throw 'input';
          telegramTicket.spent=true;
          let status=path.send?'sent':path.voice?'draft':'verified';
          const simulated=params.get('telegramFixture');
          if(simulated==='slow')await wait(1500);
          if(!telegramTicket||telegramTicket.id!==a.ticket||quiet)throw 'stopped';
          telegramPlan(version);
          if(['unknown','choose','occupied','unbound','recheck','limit'].includes(simulated??''))status=simulated!;
          let note:string|null=null;
          if(status==='draft'||status==='unbound'){
            noteText=input.kind==='draft'?input.phrase:'Привет, я Мика и меня сильно прокачали';
            noteReady=true;note=noteOrigin=String(++noteId);
            void emit('mika://ui',{action:'voice_note',available:true});
          }
          return {version,status,scrolls:Math.min(path.limit,4),note,message:''};
        })();
        case 'voice_note_preview':
          return noteReady&&!quiet&&(!a.origin||a.origin===noteOrigin) ? { id: noteId, recipient: 'Алексей Новиков', account: '@owner', text: noteText, millis: 4200, opus: introForNote.split(',')[1] } : null;
        case 'voice_note_retake':
          if (a.id !== noteId || !noteReady || typeof a.text !== 'string' || !a.text.trim()) return false;
          noteText = a.text;
          noteId++;
          return true;
        case 'voice_note_discard':
          if (a.id !== noteId || !noteReady) return false;
          noteReady = false;
          return true;
        case 'get_emotion':
          return 'neutral';
        case 'get_history':
          return structuredClone(findConversation(openConversation)?.history ?? []);
        case 'send_message': {
          if(!quiet&&!mockFiles.length&&parallel?.prompt(String(a.text)))return true;
          // No reply comes; the message goes into the open conversation of the list.
          const c = findConversation(openConversation);
          const files = mockFiles.map(({ kind, name }) => ({ kind, name }));
          if (c) {
            c.history.push(files.length > 0 ? { role: 'user', text: String(a.text ?? ''), attachments: files } : { role: 'user', text: String(a.text ?? '') });
            c.updated = Date.now();
            if (!c.title) c.title = String(a.text ?? '').slice(0, 40);
          }
          if (files.length > 0) {
            // The files go with the message: the chat shows them under it and the list empties.
            mockPictureSent ||= files.some((f) => f.kind === 'image');
            mockFiles = [];
            send({ type: 'user_text', text: String(a.text ?? '') });
            send({ type: 'user_attachments', items: files });
            void emit('attachments-changed', attachViewOf());
          }
          return null;
        }
        case 'list_attachments':
          return attachViewOf();
        case 'pick_attachments':
          return mockAttach([
            { kind: 'text', name: 'Договор поставки.pdf' },
            { kind: 'image', name: 'фото витрины.jpg' },
            { kind: 'text', name: 'setup.exe' },
          ]);
        case 'attach_bytes': {
          const bytes = args instanceof Uint8Array ? args : new Uint8Array();
          const png = bytes[0] === 0x89 && bytes[1] === 0x50;
          return mockAttach([png ? { kind: 'image', name: 'image.png' } : { kind: 'text', name: 'вставка.txt' }]);
        }
        case 'remove_attachment':
          mockFiles = mockFiles.filter((f) => f.id !== a.id);
          return attachViewOf();
        case 'list_conversations':
          return conversationsView();
        case 'open_conversation':
          if (!findConversation(a.id)) throw 'Этого диалога уже нет';
          openConversation = String(a.id);
          return conversationsView();
        case 'new_conversation':
        case 'clear_history':
          if ((findConversation(openConversation)?.history.length ?? 0) > 0) newMockConversation();
          return cmd === 'clear_history' ? null : conversationsView();
        case 'rename_conversation': {
          const c = findConversation(a.id);
          if (!c) throw 'Этого диалога уже нет';
          const title = String(a.title ?? '').replace(/\s+/g, ' ').trim();
          const first = c.history.find((m) => m.role === 'user')?.text ?? '';
          const pick = title || first.replace(/\s+/g, ' ').trim();
          c.title = pick.length > 40 ? `${pick.slice(0, 39).trimEnd()}…` : pick;
          return conversationsView();
        }
        case 'pin_conversation': {
          const c = findConversation(a.id);
          if (!c) throw 'Этого диалога уже нет';
          c.pinned = a.pinned === true;
          return conversationsView();
        }
        case 'delete_conversation': {
          const gone = String(a.id);
          if (gone === openConversation) newMockConversation();
          conversations = conversations.filter((c) => c.id !== gone);
          return conversationsView();
        }
        case 'delete_unpinned_conversations': {
          const before = conversations.length;
          conversations = conversations.filter((c) => c.pinned || c.id === openConversation);
          return before - conversations.length;
        }
        case 'set_history_keep':
          if (![7, 30, 90, 365, 0].includes(Number(a.days))) throw `unknown choice: ${a.days}`;
          keepDays = Number(a.days);
          return null;
        case 'desk_frame':
          if(pinMode==='quiet') return {key:'runs',status:'masked',headline:'',lines:[]};
          if(pinMode==='bad') return {key:'runs',status:'broken',headline:'PRIVATE',lines:[]};
          return {key:'runs',status:'live',headline:lang==='en'?'Project build':'Проверка проекта',lines:[lang==='en'?'47 of 48':'Готово 47 из 48'],progress:97};
        case 'desk_gesture':
          pinActs.push(String(a.action));
          return null;
        case 'desk_sync': {
          window.dispatchEvent(new CustomEvent('mika-pins',{detail:a.rows}));
          return null;
        }
        case 'get_ui_settings':
          return {
            confirmation_mode: mode,
            name,
            on_call: quiet,
            speak_replies: true,
            microphone_enabled: params.has('mic'),
            screen_enabled: false,
            web_enabled: true,
            avatar_in_island: inIsland,
            avatar_on_desktop: onDesktop,
            windowed,
            onboarded,
          };
        case 'get_update_info':
          return {
            current: appVersion,
            manifest_url: params.has('own_update') ? 'https://example.com/mika-update.json' : '',
            default_url: '',
            automatic_checks_allowed: false,
            check_at_start: false,
            available: params.has('update') ? { version: '0.3.0', notes: 'Перетаскивание островка\nАктивационная фраза' } : null,
          };
        case 'check_update':
          return params.has('update') ? { version: '0.3.0', notes: '' } : null;
        case 'set_wake':
        case 'set_wake_engine':
          return 'on';
        case 'set_window_mode':
          windowed = a.windowed === true;
          return null;
        case 'set_assistant_name':
          name = String(a.value).trim();
          emit('mika://ui', { action: 'settings_changed' });
          return null;
        case 'get_personas':
          return personaView();
        case 'set_persona': {
          const choice = String(a.choice);
          if (READY_PERSONAS.includes(choice)) persona = choice;
          else if (findOwn(choice)) persona = findOwn(choice)!.name;
          else throw 'Такого характера нет';
          emit('mika://ui', { action: 'settings_changed' });
          return personaView();
        }
        case 'save_custom_persona': {
          const old = a.old == null ? null : String(a.old);
          const ownName = String(a.name).trim();
          const prompt = String(a.prompt).trim();
          if (!ownName) throw 'У характера нет имени';
          if (!prompt) throw 'Опиши характер хотя бы парой слов';
          const clash = [...READY_PERSONAS, ...READY_PERSONA_NAMES, 'custom'].some((r) => foldName(r) === foldName(ownName));
          const twin = ownPersonas.find((p) => foldName(p.name) === foldName(ownName) && (old === null || foldName(p.name) !== foldName(old)));
          if (clash || twin) throw 'Это имя уже занято другим характером';
          if (old === null) {
            if (ownPersonas.length >= 10) throw 'Своих характеров уже 10: удали один, чтобы добавить новый';
            ownPersonas = [...ownPersonas, { name: ownName, prompt }];
          } else {
            const was = findOwn(old);
            if (!was) throw 'Такого характера нет';
            if (persona === was.name) persona = ownName;
            ownPersonas = ownPersonas.map((p) => (p === was ? { name: ownName, prompt } : p));
          }
          return personaView();
        }
        case 'delete_custom_persona': {
          const was = findOwn(String(a.name));
          if (!was) throw 'Такого характера нет';
          ownPersonas = ownPersonas.filter((p) => p !== was);
          if (persona === was.name) persona = 'caring';
          return personaView();
        }
        case 'set_adult':
          adultMode = a.on === true;
          return personaView();
        case 'set_avatar_placement':
          inIsland = a.inIsland === true;
          onDesktop = a.onDesktop === true;
          emit('mika://ui', { action: 'settings_changed' });
          return null;
        case 'get_pending_confirm':
          return null;
        case 'get_llm_settings':
          return { ...mockLlm };
        case 'provider_has_key':
          return mockLlm.has_key && a.kind === mockLlm.kind && a.baseUrl === mockLlm.base_url;
        case 'forget_llm_key':
          mockLlm.has_key = false;
          return null;
        case 'save_llm_settings':
          if (mockLlm.kind !== a.kind || mockLlm.base_url !== a.baseUrl) mockLlm.has_key = false;
          mockLlm.kind = String(a.kind);
          mockLlm.model = String(a.model);
          mockLlm.base_url = String(a.baseUrl);
          mockLlm.reasoning_effort = a.reasoningEffort ? String(a.reasoningEffort) : null;
          if (typeof a.apiKey === 'string') mockLlm.has_key = !!a.apiKey;
          return mockLlm.has_key;
        case 'model_reasoning': {
          const model = String(a.model);
          const base = String(a.baseUrl).replace(/\/+$/, '');
          const direct = a.kind === 'openai' && (!base || base === 'https://api.openai.com/v1');
          const levels = ['low', 'medium', 'high', 'xhigh', 'max'];
          if (direct && ['gpt-6-luna', 'gpt-6-sol', 'gpt-6.3-astra'].includes(model)) {
            return { api: 'responses', source: 'documentation', supported: true,
              levels: model.endsWith('astra') ? levels : ['none', ...levels] };
          }
          if (a.refresh && a.kind === 'ollama') return { api: 'ollama', source: 'catalog', supported: true, levels: ['off','on'] };
          if (a.refresh && a.kind === 'anthropic') return { api: 'anthropic', source: 'catalog', supported: true, levels: ['low','high'] };
          return { api: null, levels: [], supported: direct && model === 'gpt-4o-mini' ? false : null, source: '' };
        }
        case 'inbox_sources': return inboxSources;
        case 'revoke_inbox_source':
          inboxSources = inboxSources.filter(s => s.task_id !== a.taskId || s.serial !== a.serial);
          return;
        case 'cloud_status': return cloudStatus();
        case 'set_confirmation_mode':
          if (a.mode === 'allow_all' && a.acknowledged !== true) throw new Error('acknowledgment required');
          if (a.mode !== 'minimum' && a.mode !== 'step_by_step' && a.mode !== 'allow_all') throw new Error('unknown mode');
          mode = a.mode;
          grant = false;
          trusted = false;
          return cloudStatus();
        case 'set_cloud_access':
          cloudBlocked = !a.ask;
          grant = false;
          trusted = false;
          return cloudStatus();
        case 'finish_onboarding':
          onboarded=true;
          return;
        case 'answer_confirm':
          if (['home', 'trustaccess', 'sendaccess'].includes(scenario)) {
            if (scenario === 'trustaccess') trusted = a.answer === 'always';
            void send({type:'confirm_resolved',id:a.id});
            setState('idle');
          }
          return;
        case 'test_provider':
          return 420;
        case 'list_rules':
          return [
            { id: 1, tool: 'open_app', pattern: 'проводник', decision: 'allow', created_at: '2026-11-10T22:00:00+03:00' },
            { id: 2, tool: 'run_shell', pattern: 'get-childitem', decision: 'allow', created_at: '2026-11-10T22:05:00+03:00' },
            { id: 4, tool: 'run_shell', pattern: 'class:system-info', decision: 'allow', created_at: '2026-11-17T10:00:00+05:00' },
            { id: 3, tool: 'kill_process', pattern: 'explorer.exe', decision: 'deny', created_at: '2026-11-10T22:07:00+03:00' },
          ];
        case 'recent_audit':
          return [
            { at: '2026-11-11T16:59:00+03:00', tool: 'open_app', target: 'explorer.exe', risk: 'low', decision: 'allow_once', decided_by: 'button' },
            { at: '2026-11-11T17:02:00+03:00', tool: 'run_shell', target: 'Get-ChildItem "$env:USERPROFILE\\Downloads"', risk: 'medium', decision: 'allow_always', decided_by: 'chat' },
            { at: '2026-11-11T17:04:00+03:00', tool: 'power', target: 'restart', risk: 'high', decision: 'deny', decided_by: 'button' },
            { at: '2026-11-11T17:06:00+03:00', tool: 'delete_to_trash', target: 'C:\\Users\\me\\Downloads\\old.zip', risk: 'high', decision: 'timeout', decided_by: 'timeout' },
            { at: '2026-11-11T17:09:00+03:00', tool: 'dictation', target: '42 знаков → winword.exe', risk: 'medium', decision: 'direct', decided_by: 'hotkey' },
            { at: '2026-11-11T17:11:00+03:00', tool: 'screen_ask', target: 'окно «Отчёт за октябрь.xlsx — Excel» (excel.exe)', risk: 'medium', decision: 'direct', decided_by: 'hotkey' },
          ];
        case 'get_general_settings':
          return {
            version: appVersion,
            autostart: false,
            shortcut: 'Ctrl+Alt+M',
            selection_shortcut: 'Ctrl+Alt+X',
            data_dir: String.raw`C:\Users\me\AppData\Roaming\Mika`,
            logs_dir: String.raw`C:\Users\me\AppData\Local\Mika\logs`,
          };
        case 'get_language':
          return lang;
        case 'get_theme':
          return { theme, accent };
        case 'set_theme': {
          const own = String(a.accent ?? '').trim();
          if (own && !/^#?[0-9a-f]{6}$/i.test(own)) throw 'A colour is #rrggbb';
          theme = String(a.theme);
          accent = own ? `#${own.replace('#', '').toLowerCase()}` : '';
          emit('mika://ui', { action: 'theme_changed', theme, accent });
          return null;
        }
        case 'set_language':
          if (a.value !== 'ru' && a.value !== 'en') throw 'No such interface language: ru or en';
          lang = a.value;
          if (params.has('welcome')) name = lang === 'en' ? 'Mika' : 'Мика';
          emit('mika://ui', { action: 'language_changed', lang });
          emit('mika://ui', { action: 'settings_changed' });
          return null;
        case 'get_tool_settings':
          return {
            web_enabled: true,
            screen_enabled: false,
            news_feed: 'https://lenta.ru/rss/news',
            groups: ['system', 'apps', 'files', 'shell', 'web', 'notes', 'daily', 'memory', 'media', 'av', 'windows', 'screen', 'images', 'commands', 'events', 'rdp'].map(
              (id) => ({ id, enabled: id !== 'rdp' }),
            ),
            tool_count: 70,
            notifications: { enabled: true, only_messengers: true, read_aloud: true },
            briefing_enabled: false,
            briefing_time: '08:30',
          };
        case 'get_ffmpeg_status':
          return ffmpegView();
        case 'set_ffmpeg_path': {
          ffmpeg.setting = String(a.value ?? '').trim();
          // Any non-empty path counts as one without ffmpeg.exe, unless it is the one from PATH.
          if (ffmpeg.setting === String.raw`C:\Tools\ffmpeg`) {
            ffmpeg.setting = '';
            ffmpeg.inPath = true;
          }
          return ffmpegView();
        }
        case 'install_ffmpeg':
          return (async () => {
            ffmpeg.downloading = true;
            for (const share of [0, 12, 31, 55, 78, 96, 100]) {
              await emit('ffmpeg-progress', share);
              await wait(350);
            }
            ffmpeg.downloading = false;
            if (params.has('ffmpeg_fail')) throw 'Контрольная сумма скачанного файла не совпала, файл удалён';
            ffmpeg.downloaded = true;
            return ffmpegView();
          })();
        case 'remove_ffmpeg':
          ffmpeg.downloaded = false;
          return ffmpegView();
        case 'open_av_file':
          return null;
        case 'get_evening_summary':
          return { ...evening };
        case 'set_evening_summary':
          evening.enabled = a.enabled === true;
          evening.time = String(a.time ?? '');
          return { ...evening };
        case 'evening_summary_now':
          return (async () => {
            await wait(600);
            await emit('mika://event', EVENING_REMARK);
            return null;
          })();
        case 'get_costs':
          return costsView();
        case 'set_costs_enabled':
          costs.enabled = a.value === true;
          return costsView();
        case 'set_cost_pause':
          costs.pauseUnattended = a.value === true;
          return costsView();
        case 'set_cost_budget':
          costs.dayLimit = Number(a.dayLimit) || 0;
          costs.monthLimit = Number(a.monthLimit) || 0;
          costs.currency = String(a.currency);
          costs.currencySaved = true;
          return costsView();
        case 'set_cost_price': {
          const price = a.price as MockPrice;
          if (![price.input_mtok, price.output_mtok, price.per_kchar, price.per_minute, price.per_image].some((n) => n > 0)) {
            throw 'Укажи хотя бы одну цену больше нуля';
          }
          costs.manual = [...costs.manual.filter((p) => !(p.provider === price.provider && p.model === price.model)), price];
          return costsView();
        }
        case 'remove_cost_price':
          costs.manual = costs.manual.filter((p) => !(p.provider === a.provider && p.model === a.model));
          return costsView();
        case 'refresh_cost_prices':
          return (async () => {
            await wait(500);
            const now = new Date();
            const two = (n: number) => String(n).padStart(2, '0');
            costs.pricesAt = `${two(now.getDate())}.${two(now.getMonth() + 1)} ${two(now.getHours())}:${two(now.getMinutes())}`;
            return costsView();
          })();
        case 'clear_costs':
          costs.empty = true;
          return costsView();
        case 'bg_jobs_snapshot':
          if (signalLost) throw new Error('offline');
          return {quiet, jobs:quiet?[]:[...jobs.values()]};
        case 'bg_job_journal': {
          const job=jobs.get(Number(a.id));
          if (quiet || !job || job.mark?.run!==a.run) return null;
          return {id:job.id, run:a.run, omitted:0, points:jobRows.get(job.id)};
        }
        case 'bg_jobs_list':
          return [...jobs.values()].filter((j) => j.state === 'queued' || j.state === 'running' || j.state === 'stopping');
        case 'bg_job_stop': {
          const job = jobs.get(Number(a.id));
          if (job?.state === 'stopping') return null;
          if (!job || (job.state !== 'queued' && job.state !== 'running')) throw 'Этого задания уже нет';
          if (job.live) {
            saveRecording(job.id);
          } else if (job.state === 'queued') {
            // A waiting job is taken off the queue at once.
            endJob(job, 'stopped', { text: 'Остановлено.' });
          } else {
            putJob({ ...job, state: 'stopping' });
            setTimeout(() => endJob(job, 'stopped', partial.get(job.id) ?? { text: 'Остановлено.' }), 600);
          }
          return null;
        }
        case 'get_research_settings':
          return researchView();
        case 'set_research_settings': {
          const folder = String(a.folder ?? '').trim();
          if (/[*?"<>|]/.test(folder)) throw 'Папка отчётов задана неверно: нужен обычный путь к папке на этом компьютере';
          research.folder = folder;
          research.model = String(a.model ?? '').trim();
          research.searches = Number(a.maxSearches);
          research.pages = Number(a.maxPages);
          research.minutes = Number(a.maxMinutes);
          research.tokens = Number(a.maxTokens);
          return researchView();
        }
        case 'cancel_document_review': return true;
        case 'game_task':return game(a);
        case 'paper_task':return paper(a);
        case 'editor_task':return editor(a);
        case 'review_documents': {
          const base = { role: 'source', bytes: 14320, version: '0123456789abcdef'.repeat(4),
            total_parts: 1, units: 14, parts: [{ label: 'Апрель', units: 14, skipped: null }], skips: [] };
          const report = [
            { ...base, name: 'Смета.xlsx', kind: 'xlsx' },
            { ...base, name: 'Акты за апрель.pdf', kind: 'pdf', bytes: 186400, total_parts: 60, units: 60,
              parts: Array.from({ length: 60 }, (_, i) => ({ label: 'стр. ' + (i + 1), units: 1, skipped: null })),
              skips: ['page_limit'] },
            { ...base, name: 'Сверка.docx', kind: 'docx', units: 0, total_parts: 0, parts: [], skips: ['protected'] },
          ];
          return params.has('slowdocs') ? new Promise(resolve => setTimeout(() => resolve(report), 460)) : report;
        }
        case 'get_rhythm_settings':
          return {
            rhythm: { breaks: true, break_every_min: 50, lively: true },
            companion: { ...companion },
            screen_enabled: !params.has('noscreen'),
            tracking: { app_time: true, clipboard: true },
            clip_count: 7,
            focus_left_s: params.has('focus') ? 1260 : null,
            calendar_enabled: true,
            remind_min: 10,
            has_calendar_url: true,
            calendar_events: 42,
            calendar_read_at: '10:45',
            calendar_error: null,
            docs_folders: [String.raw`~\Documents\Работа`, String.raw`D:\Договоры`],
            docs: { files: 128, chunks: 2310, embedded: 2310, running: false, last_run: 0, error: null, progress: null },
          };
        case 'set_companion': {
          if (a.enabled && !companion.enabled && params.has('noscreen')) {
            throw 'Напарнику нужен «Экран»: включи его в шапке чата или в разделе «Инструменты».';
          }
          companion.enabled = Boolean(a.enabled);
          companion.every_s = Math.min(300, Math.max(20, Number(a.everyS)));
          return null;
        }
        case 'get_island_settings':
          return { city: 'Пермь', hide_in_games: true, monitor: '', monitors: [String.raw`\\.\DISPLAY1`, String.raw`\\.\DISPLAY2`] };
        case 'idle_info':
          return {
            weather: { temp: -10, text: 'ясно' },
            reminder: params.has('timer') ? { due_at: Math.floor(Date.now() / 1000) + 581, text: 'Выключить чайник' } : null,
            track: params.has('track') ? { title: 'Кукушка', artist: 'Кино' } : null,
          };
        case 'get_memory':
          return {
            facts: [
              { id: 1, created_at: '2026-11-10T22:00:00+03:00', text: 'Кота зовут Барсик' },
              { id: 2, created_at: '2026-11-11T09:00:00+03:00', text: 'Любит чай без сахара' },
            ],
            other_conversations: conversations.filter((c) => !c.pinned && c.id !== openConversation).length,
            keep_days: keepDays,
            embedding_base_url: '',
            embedding_model: params.has('embed') ? 'openai/text-embedding-3-small' : '',
            has_embedding_key: false,
            llm_base_url: 'https://routerai.ru/api/v1',
          };
        case 'test_embedding':
          return 1536;
        case 'unlink_flow_source': {
          const item = flowSources.find(row => row.version_key === a.versionKey);
          if (!item?.linked) return false;
          item.linked = false;
          if (item.state === 'linked') item.state = 'ready';
          return true;
        }
        case 'open_control_lab':
          window.open('?mock=control-lab&view=control-lab', '_blank');
          return;
        case 'control_lab': {
          if (params.has('unavailable')) throw 'Проверка недоступна';
          const now = performance.now();
          if (a.action === 'start') {
            lastEscape = -Infinity;
            stepAt = now;
            lab = { key: lab.key + 1, phase: 'scrolling', count: 0, stopped_at: null, escaped: false, synthetic_ignored: true, reply_denied: false, shared: Boolean(a.shared) };
          } else if (Number(a.key) !== lab.key) throw 'closed';
          if (a.action === 'resume') { lab.phase = 'scrolling'; stepAt = now; }
          if (a.action === 'cancel') lab.phase = 'cancelled';
          if (lab.phase === 'scrolling' && now - stepAt >= 260) {
            stepAt = now;
            lab.count++;
            if (lab.count === 48) lab.phase = 'finished';
          }
          if (lab.phase === 'waiting' && now - stopped >= 1250) {
            lab.phase = 'passed'; lab.reply_denied = true;
          }
          return structuredClone(lab);
        }
        case 'project_exercise':
          projectKey = Number(a.key);
          projectMetadata=code.open(a.language as Language);
          return projectMetadata;
        case 'project_checks':
          if (projectKey !== Number(a.key)) throw 'revoked';
          if((a.request as {action:string}).action==='resume') return projectMetadata;
          {
            const response=code.respond(a.request);
            if(parallel&&typeof response==='number'&&(a.request as {action:string}).action==='begin'){
              putJob(parallel.start(response));
            }
            return response;
          }
        case 'review_project': {
          code.reset();
          projectKey = Number(a.key);
          const sample = { encoding: 'utf8', lines: 'crlf', bytes: 763, sha256: '93845dd7bc889001'.repeat(4) };
          const roots = [String.raw`D:\Код\Mika`];
          const exclusions = a.exclude ? [roots[0] + '\\finance'] : [];
          const files = ['src/main.rs', 'src/lib.rs', 'Cargo.toml', 'notes.txt'].map((path, id) => ({
            id, path, root: 0, disk: sample, active: id === 1 ? { ...sample, sha256: '4e308bc5ad24778f'.repeat(4) } : sample,
            editor: id === 1 ? 17 : null,
            vcs: { disk: id === 0 ? 'modified' : 'unchanged', staged: id === 2, index_blob: '53c86d0213cea58', head_blob: '7a9d265b43e65ba' }
          }));
          const skips = [{ root: 0, path: 'target', reason: 'generated' }, { root: 0, path: 'src/deps', reason: 'linked' },
            { root: 0, path: null, reason: 'private' }, ...(a.exclude ? [{ root: 0, path: 'finance', reason: 'excluded' }] : [])];
          const view = { task_id: 17, epoch: 1, roots, exclusions, files, complete: false, bytes: 3052, skip_count: skips.length, skips,
            git: [{ branch: 'dev-1.0.0', state: 'ready', head: '6a4d316bc28af051', index_version: '7c8111d1069ae4f1', deleted: [{ path: 'old.rs', staged: true }] }] };
          projectMetadata=view;
          return params.has('slowproject') ? new Promise(resolve => setTimeout(() => resolve(view), 620)) : view;
        }
        case 'project_is_open': return projectKey === Number(a.key);
        case 'close_project':
          if (projectKey !== Number(a.key)) return false;
          projectKey = 0;
          code.reset();
          projectMetadata=null;
          return true;
        case 'project_excerpt': {
          if (projectKey !== Number(a.key)) throw 'revoked';
          if (params.has('revokedproject')) {
            projectKey = 0;
            return new Promise(resolve => setTimeout(() => resolve({ text: 'LATE_RESPONSE', truncated: false }), 90));
          }
          const text = [
            'use mika::App;\n\nfn main() {\n    let app = App::local();\n    app.run();\n}\n',
            'pub fn hello() -> String {\n    String::from("Привет, я Мика!")\n}\n',
            '[package]\nname = "mika"\nversion = "0.7.0-dev"\n',
            'Проверить работу без ключа.',
          ][Number(a.file)];
          return { text, truncated: false };
        }
        case 'preview_flow_sources': return structuredClone(flowSources);
        case 'link_flow_sources': {
          if (staleFlow) {
            staleFlow = false;
            throw new Error('Список источников изменился. Обнови просмотр и проверь выбор.');
          }
          const rows = flowSources.filter(s => (a.selected as string[]).includes(s.version_key) && s.state === 'ready');
          rows.forEach(s => { s.linked = true; s.state = 'linked'; });
          return rows.length;
        }
        case 'list_commands':
          return [{ id: 1, name: 'Рабочий режим', prompt: 'Открой Блокнот, калькулятор и сайт почты' }];
        case 'list_skills':
          return structuredClone({ skills: mockSkills, suggest: skillOffers });
        case 'delete_skill': {
          const before = mockSkills.length;
          mockSkills = mockSkills.filter((s) => s.name.toLowerCase() !== String(a.name).toLowerCase());
          return mockSkills.length < before;
        }
        case 'set_skill_offers':
          skillOffers = a.on === true;
          return null;
        case 'skill_offer_accept': {
          if (params.has('stale')) throw 'Эти шаги уже сменились новыми. Попроси словами сохранить навык из последних действий.';
          void (async () => {
            send({ type: 'user_text', text: 'Сохрани это как навык' });
            setState('thinking');
            send({ type: 'tool_started', id: 's1', name: 'skill_save', summary: 'Сохранить навык «Утро»' });
            await wait(500);
            send({ type: 'tool_finished', id: 's1', name: 'skill_save', ok: true, output: 'Навык «Утро» сохранён.', elapsed_ms: 40 });
            mockSkills = [...mockSkills, MORNING_SKILL];
            await say('Сохранила навык «Утро». Напиши «утро», и я повторю эти шаги.');
            setState('idle');
          })();
          return null;
        }
        case 'list_reminders':
          return [
            { id: 1, due_at: Math.floor(Date.now() / 1000) + 581, text: 'Выключить чайник', kind: 'remind', repeat: 'none' },
            { id: 2, due_at: Math.floor(Date.now() / 1000) + 40000, text: 'Расскажи погоду и курс доллара', kind: 'task', repeat: 'daily' },
          ];
        case 'get_events':
          // A copy, as over the real bridge: the page must not hold the mock's own objects.
          return structuredClone(events);
        case 'set_events_enabled':
          events.enabled = a.value === true;
          return null;
        case 'set_trigger_enabled': {
          const found = events.triggers.find((tr) => tr.id === a.id);
          if (found) found.enabled = a.enabled === true;
          return found !== undefined;
        }
        case 'delete_trigger': {
          const before = events.triggers.length;
          events.triggers = events.triggers.filter((tr) => tr.id !== a.id);
          return events.triggers.length < before;
        }
        case 'stop_wait': {
          const before = events.waits.length;
          events.waits = events.waits.filter((w) => w.id !== a.id);
          return events.waits.length < before;
        }
        case 'list_mcp':
          return [
            { name: 'files', command: 'npx', args: ['-y', '@modelcontextprotocol/server-filesystem', String.raw`C:\Data`], url: '', has_token: false, enabled: true, tools: 11, error: null },
            { name: 'remote', command: '', args: [], url: 'https://mcp.example.com/mcp', has_token: true, enabled: true, tools: 4, error: null },
            { name: 'broken', command: 'nope', args: [], url: '', has_token: false, enabled: true, tools: null, error: 'сервер «broken» закрылся' },
          ];
        case 'personal_telegram_status':
          return personalState();
        case 'personal_telegram_connect':
          savedLogin = a.remember === true;
          linkedPhase = params.has('twoStep') ? 'password' : 'ready';
          return personalState();
        case 'personal_telegram_password':
          linkedPhase = 'ready';
          return true;
        case 'personal_telegram_disconnect':
          linkedPhase = 'idle';
          savedLogin = false;
          return personalState();
        case 'get_telegram':
          return tgView();
        case 'set_telegram_voice':
          tg.voice_in = a.voiceIn === true;
          tg.voice_reply = a.voiceReply === true;
          return tgView();
        case 'test_telegram':
          return 'mika_home_bot';
        case 'get_media_providers':
          return { vision_model: '', image_base_url: '', image_model: '', has_image_key: false };
        case 'set_conversation':
          return null;
        case 'edit_spelling':
          spellings = spellings.filter(w => w.heard !== a.heard);
          if (a.written) spellings.push({ heard: String(a.heard), written: String(a.written) });
          return spellings;
        case 'get_voice_settings':
          return {
            speak_replies: true,
            voice: '',
            rate: 1,
            voices: [
              { name: 'Microsoft Irina', language: 'ru-RU' },
              { name: 'Microsoft David', language: 'en-US' },
            ],
            has_russian: true,
            tts: params.has('cloud') || params.has('drama') ? 'provider' : 'windows',
            tts_model: params.has('drama') ? 'fish-audio/drama-3' : 'google/gemini-3.8-flash-lite-tts',
            tts_voice: 'Kore',
            tts_cache: true,
            tts_cache_bytes: 3_400_000,
            stt_model: 'qwen/qwen3-asr-0.6b',
            stt_language: 'ru',
            speech_base_url: '',
            has_speech_key: false,
            llm_base_url: 'https://routerai.ru/api/v1',
            microphone_enabled: true,
            microphone_found: !params.has('nomic'),
            listen_shortcut: 'Ctrl+Alt+K',
            input_device: '',
            input_devices: params.has('nomic') ? [] : ['Микрофон (USB Audio)', 'Гарнитура (Bluetooth)'],
            wake_enabled: true,
            wake_phrase: 'Мика',
            wake_status: 'on',
            vosk_installed: params.has('vosk'),
            vosk_downloading: false,
            vosk_bytes: 141_000_000,
            sherpa_installed: params.has('sherpa'),
            sherpa_downloading: false,
            sherpa_bytes: 52_000_000,
            wake_engine: params.get('wake') ?? 'auto',
            // As `WakeEngineChoice::resolve`: the choice, or Windows without its files.
            wake_engine_used: ((choice: string, sherpa: boolean, vosk: boolean) =>
              choice === 'auto'
                ? sherpa ? 'sherpa' : vosk ? 'vosk' : 'windows'
                : (choice === 'sherpa' && sherpa) || (choice === 'vosk' && vosk) ? choice : 'windows')(
              params.get('wake') ?? 'auto',
              params.has('sherpa'),
              params.has('vosk'),
            ),
            follow_up: true,
            local_recognition: false,
            tiny_asr: false,
            tiny_installed: !params.has('missingTiny'),
            continuous: false,
            spellings,
            quick: !params.has('noquick'),
            duck_media: true,
            tts_style: '',
            tone_by_mood: true,
            brief_long: true,
            tts_expressive: params.has('drama'),
            expressive_model: params.has('drama'),
            mood_directions: params.has('moodvoice'),
          };
        case 'set_mood_directions':
          return null;
        case 'save_speech_settings':
          // Whether the saved model understands speech marks, as the app decides it.
          return /drama/i.test(String(a.ttsModel ?? ''));
        case 'test_microphone':
          return 'какая сегодня погода';
        case 'problem_report':
          return 'Mika ' + appVersion + '\nProvider: openai · https://routerai.ru/api/v1 · mistralai/mistral-nemo\n\n--- log ---\n[INFO] Mika starting';
        case 'load_picture':
          return 'data:image/svg+xml;base64,' + btoa('<svg xmlns="http://www.w3.org/2000/svg" width="320" height="200"><rect width="320" height="200" fill="#51308f"/><circle cx="160" cy="100" r="60" fill="#ff7eb6"/></svg>');
        case 'hotkeys_get':
          return hotkeysView();
        case 'hotkeys_set': {
          const combo = String(a.combo ?? '');
          if (combo === 'Ctrl+Alt+KeyM') throw 'Это сочетание уже у действия «Открыть чат»';
          if (combo === 'Shift+Win+KeyS') throw 'Сочетание Win+Shift+S занято другой программой, прежнее оставлено';
          // The app stores a tidy form: `KeyJ` becomes `J`.
          hk.custom[String(a.action)] = combo.replace(/(?:Key|Digit)(\w)$/, '$1');
          return hotkeysView();
        }
        case 'hotkeys_reset':
          delete hk.custom[String(a.action)];
          return hotkeysView();
        case 'hotkeys_pause':
          return null;
        case 'dictation_set_enabled':
          hk.dictation = a.value === true;
          return hotkeysView();
        case 'screen_ask_set_enabled':
          hk.screenAsk = a.value === true;
          return hotkeysView();
        case 'screen_ask_preview':
          return 'data:image/svg+xml;base64,' + btoa(SCREEN_ASK_PICTURE);
        case 'screen_ask_send':
          if (params.has('screen_off')) throw 'Просмотр экрана выключен. Включи переключатель «Экран» в шапке чата.';
          // The command answers at once; the reply comes by events.
          screenAskReply(String(a.question ?? ''));
          return null;
        case 'screen_ask_listen':
          return (async () => {
            setState('listening');
            await wait(1500);
            screenAskReply('что значит красная ячейка?');
            return true;
          })();
        case 'screen_ask_cancel':
          return null;
        case 'backup_export':
          return (async () => {
            // The two checks Rust makes before the save dialog opens.
            if (a.protect === true) {
              if ([...String(a.password ?? '')].length < 10) throw 'Пароль короче 10 знаков';
              if (a.password !== a.repeat) throw 'Пароли не совпадают';
            }
            if (params.has('backup_cancel')) return null;
            await wait(900);
            if (params.has('backup_fail')) throw 'Файл копии не записался: на диске нет места';
            return { path: BACKUP_FILE.path, bytes: BACKUP_FILE.bytes, encrypted: a.protect === true, keys: a.protect === true ? 5 : 0 };
          })();
        case 'backup_reveal':
          return null;
        case 'backup_import_pick': {
          if (params.has('backup_cancel')) return null;
          if (params.has('backup_newer')) throw 'Копия сделана более новой версией (формат 2). Обнови приложение и повтори';
          const plain = params.has('backup_plain');
          return { ...BACKUP_FILE, encrypted: !plain, keys: plain ? 0 : BACKUP_FILE.keys };
        }
        case 'backup_import_preview':
          return (async () => {
            await wait(900);
            const plain = params.has('backup_plain');
            if (params.has('backup_wrong') || (!plain && !a.password)) throw 'Пароль не подошёл';
            if (!plain) return BACKUP_PREVIEW;
            // A copy without a password: no keys inside, so the key of this PC would go to the address from the copy.
            return {
              ...BACKUP_PREVIEW,
              file: { ...BACKUP_FILE, encrypted: false, keys: 0 },
              categories: BACKUP_PREVIEW.categories.map((c) => (c.id === 'secrets' ? { ...c, in_file: 0, available: false, selected: false } : c)),
              secrets: [],
              addresses: BACKUP_PREVIEW.addresses.map((x) => ({ ...x, key_in_file: false })),
              // The bot token of this PC would obey the owner from the copy.
              mcp: BACKUP_PREVIEW.mcp.map((x) => ({ ...x, token_in_file: false })),
              telegram: { ...BACKUP_PREVIEW.telegram, token_in_file: false },
            };
          })();
        case 'backup_import_apply':
          return (async () => {
            await wait(900);
            const ticked = (a.categories ?? []) as string[];
            const plain = params.has('backup_plain');
            const settings = ticked.includes('settings');
            const failed = ticked.includes('secrets') && params.has('backup_keysfail') ? [{ kind: 'telegram', name: null }] : [];
            const keys = ticked.includes('secrets') && !plain ? BACKUP_RESULT.keys_written - failed.length : 0;
            // A scenario of a saved command comes back only with its command; every one that comes is off.
            const comes = BACKUP_SCENARIOS.filter((s) => s.action.kind !== 'command' || (ticked.includes('commands') ? s.command_in_file : s.command_here));
            const scenarios = ticked.includes('scenarios') ? comes.length : 0;
            return {
              ...BACKUP_RESULT,
              restored: BACKUP_RESULT.restored
                .filter((r) => ticked.includes(r.id) && !(r.id === 'secrets' && keys === 0) && !(r.id === 'scenarios' && scenarios === 0))
                .map((r) => (r.id === 'secrets' ? { ...r, count: keys } : r.id === 'scenarios' ? { ...r, count: scenarios } : r)),
              keys_written: keys,
              keys_failed: failed,
              switched_off: [...(settings ? BACKUP_RESULT.switched_off : []), ...(scenarios > 0 ? [{ id: 'scenarios', count: scenarios }] : [])],
              scenarios_without_command: ticked.includes('scenarios') ? BACKUP_SCENARIOS.length - comes.length : 0,
              docs_folders: settings ? BACKUP_RESULT.docs_folders : [],
              restart_needed: settings || ticked.includes('history') || keys > 0,
            };
          })();
        case 'backup_import_cancel':
        case 'backup_restart':
          return null;
        case 'journal_view':
          return journalView();
        case 'journal_read': {
          const query = (a.query ?? null) as Record<string, unknown> | null;
          if (params.has('journal_fail') && query?.before) throw 'The log file could not be read: access is denied';
          return journalRead(query);
        }
        case 'journal_tail': {
          const after = typeof a.after === 'number' ? a.after : 0;
          // Oldest first, as the app sends them.
          return { rows: structuredClone(journal.rows.filter((r) => r.seq !== null && r.seq > after).reverse()), last: journal.lastSeq };
        }
        case 'set_journal': {
          const s = (a.settings ?? {}) as { level?: string; content?: boolean; keep_days?: number; keep_files?: number };
          if (params.has('journal_fail')) throw 'The settings were not saved: config.toml is read-only';
          if (!Number.isInteger(s.keep_days) || Number(s.keep_days) < 1 || Number(s.keep_days) > 365) throw 'Keep days: a whole number from 1 to 365';
          journal.level = String(s.level);
          journal.content = s.content === true;
          journal.keepDays = Number(s.keep_days);
          journal.keepFiles = Number(s.keep_files);
          journalWrite('info', 'app', 'settings saved: log');
          return journalView();
        }
        case 'journal_export':
          return (async () => {
            await wait(400);
            if (params.has('journal_cancel')) return null;
            return String.raw`C:\Users\me\Documents\mika-journal-2026-11-14.txt`;
          })();
        case 'journal_clear':
          journal.rows = [];
          journalWrite('info', 'app', 'journal cleared');
          return journalView();
        case 'journal_crash_seen':
          journal.crashed = false;
          return null;
        case 'avatar_motions':
          return [{ id: 'aaaaaaaaaaaaaaaa', name: 'Победный танец', ms: 4200 }];
        case 'avatar_motion_add':
        case 'avatar_motion_rename':
        case 'avatar_motion_delete':
        case 'avatar_motion_play':
        case 'avatar_hover':
        case 'avatar_dragging':
        case 'avatar_cursor_wanted':
        case 'avatar_look':
          return look;
        case 'poke_avatar': {
          // The first click as the emotion core answers it for the caring character.
          const faces: Record<string, string> = { crown: 'joy', face: 'shy', hand: 'joy', other: 'surprise' };
          const face = faces[String(a.part)] ?? 'joy';
          return face;
        }
        case 'avatar_set_look':
          look = { ...(args as { look: typeof look }).look };
          emit('mika://ui', { action: 'avatar_look_changed' });
          return look;
        case 'avatar_scale_step':
          look = { ...look, scale: Math.min(1.6, Math.max(0.6, Math.round((look.scale + ((args as { delta: number }).delta > 0 ? 0.1 : -0.1)) * 10) / 10)) };
          emit('mika://ui', { action: 'avatar_look_changed' });
          return look.scale;
        case 'avatar_models':
          return { active: activeModel, models: avatarModels };
        case 'avatar_model_profile': {
          const found = avatarProfiles.get(String(a.id));
          if (!found) throw 'Такой модели нет';
          return found;
        }
        case 'avatar_model_stills': {
          const id = String(a.id);
          const saved = avatarStills.get(id);
          if (saved) return saved;
          if (!avatarModels.find((m) => m.id === id)?.has_stills) return [];
          const drawn = MOCK_STILL_NAMES.map((name) => ({ name, png_base64: mockStill(name) }));
          avatarStills.set(id, drawn);
          return drawn;
        }
        case 'avatar_model_bytes':
          // `&vrm`: the file a developer put beside this module.
          if (!params.has('vrm')) throw 'Файл модели повреждён';
          // `&vrm=name` serves `src/dev/name.vrm`; a bare `&vrm=1` serves `sample.vrm`.
          const file = /^[a-z0-9_-]+$/i.test(params.get('vrm') ?? '') && params.get('vrm') !== '1' ? params.get('vrm') : 'sample';
          return fetch(`/src/dev/${file}.vrm`).then((r) => {
            if (!r.ok) throw `Нет файла frontend/src/dev/${file}.vrm`;
            return r.arrayBuffer();
          });
        case 'avatar_model_add': {
          if (avatarModels.some((m) => m.id === MOCK_MODEL_2)) return avatarModels.find((m) => m.id === MOCK_MODEL_2);
          const added = { id: MOCK_MODEL_2, title: 'Вторая модель', author: 'Другой автор', license: 'CC_BY; Everyone; Allow', spec: '0.x', size_bytes: 38_200_000, has_stills: false };
          avatarModels.push(added);
          avatarProfiles.set(added.id, mockProfile(added.title));
          return added;
        }
        case 'avatar_model_select':
          activeModel = String(a.id);
          modelChanged();
          return null;
        case 'avatar_model_delete': {
          const at = avatarModels.findIndex((m) => m.id === a.id);
          if (at < 0) throw 'Такой модели нет';
          avatarModels.splice(at, 1);
          if (activeModel === a.id) activeModel = '';
          modelChanged();
          return null;
        }
        case 'avatar_model_set_slot': {
          const found = avatarProfiles.get(String(a.id));
          if (!found) throw 'Такой модели нет';
          const emotion = String(a.emotion);
          found.slots[emotion] = typeof a.expression === 'string' ? { source: 'manual', mix: [[a.expression, 1]] } : mockAutoSlot(emotion);
          modelChanged();
          return found;
        }
        case 'avatar_model_set_lip': {
          const found = avatarProfiles.get(String(a.id));
          if (!found) throw 'Такой модели нет';
          found.lip = Math.min(1.5, Math.max(0, Number(a.lip)));
          modelChanged();
          return found;
        }
        case 'avatar_model_save_stills': {
          const id = String(a.id);
          const given = (a.stills as { name: string; png_base64: string }[]).map((s) => ({ name: s.name, png_base64: s.png_base64.split(',').pop() ?? '' }));
          const kept = new Map((avatarStills.get(id) ?? []).map((s) => [s.name, s]));
          for (const s of given) kept.set(s.name, s);
          avatarStills.set(id, MOCK_STILL_NAMES.filter((n) => kept.has(n)).map((n) => kept.get(n)!));
          const listed = avatarModels.find((m) => m.id === id);
          if (listed) listed.has_stills = kept.size >= MOCK_STILL_NAMES.length;
          modelChanged();
          return null;
        }
        case 'avatar_model_failed':
          console.info('[mock] avatar_model_failed', a.id, a.kind);
          return null;
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );

  const send = (payload: unknown) => emit('mika://event', payload);
  const setState = (to: string) => {
    send({ type: 'state_changed', from: state, to });
    state = to;
  };
  const feel = (emotion: string) => send({ type: 'emotion_changed', emotion });
  const say = async (text: string) => {
    setState('speaking');
    for (const w of text.split(' ')) {
      send({ type: 'assistant_delta', text: w + ' ' });
      await wait(110);
    }
    send({ type: 'assistant_text', text });
    // The voice reads it phrase by phrase, a little behind the text.
    void (async () => {
      for (const phrase of text.split(/(?<=[.!?])\s+/)) {
        const steps = Math.max(1, Math.round((phrase.length * 65) / 20));
        const levels = Array.from({ length: steps }, (_, i) => Math.round(255 * Math.abs(Math.sin(i / 2.3)) * (i % 17 === 16 ? 0 : 1)));
        send({ type: 'voice_phrase', text: phrase, frame_ms: 20, levels });
        await wait(steps * 20);
        send({ type: 'voice_quiet' });
        await wait(250);
      }
    })();
  };
  const click = (selector: string) => (document.querySelector(selector) as HTMLElement | null)?.click();

  setTimeout(async () => {
    // The page may still be loading modules: wait until it is mounted and listening.
    while (!document.querySelector('.iw, .stage, .win')) await wait(50);
    await wait(300);
    switch (scenario) {
      case 'listen':
        setState('listening');
        break;
      case 'think':
        setState('thinking');
        feel('think');
        send({ type: 'tool_started', id: 'c1', name: 'get_weather', summary: 'Смотрю погоду…' });
        break;
      case 'speak':
        send({ type: 'user_text', text: 'Какая на улице погода?' });
        await say(REPLY);
        break;
      case 'chat':
        click('.iw');
        if (params.has('lesson')) break; // a second order would interrupt the guide
        await wait(700);
        send({ type: 'user_text', text: 'Какая на улице погода?' });
        setState('thinking');
        feel('think');
        send({ type: 'tool_started', id: 'c1', name: 'get_weather', summary: 'Поиск погоды' });
        await wait(400);
        send({ type: 'tool_finished', id: 'c1', name: 'get_weather', ok: true, output: '', elapsed_ms: 400, data: WEATHER });
        feel('neutral');
        await say(REPLY);
        setState('idle');
        send({ type: 'user_text', text: 'Убавь громкость' });
        setState('thinking');
        send({ type: 'tool_started', id: 'c2', name: 'volume', summary: 'Громкость 40%' });
        await wait(200);
        send({ type: 'tool_finished', id: 'c2', name: 'volume', ok: true, output: '', elapsed_ms: 60, data: { kind: 'volume', level: 40, was: 60 } });
        await say('Готово, сделала **тише**. Файл `заметки.txt` не трогала.');
        feel('joy');
        setState('idle');
        break;
      case 'reminder':
        send({ type: 'reminder_fired', id: 1, text: 'Выключить чайник', kind: 'remind', late_s: 0 });
        break;
      case 'skills': {
        // Three actions in a row without an error: the chip comes under the reply.
        click('.iw');
        await wait(700);
        send({ type: 'user_text', text: 'Открой почту и Telegram, скажи погоду и сделай потише' });
        setState('thinking');
        const steps: [string, string, string][] = [
          ['c1', 'open_url', 'Открыть сайт в браузере'],
          ['c2', 'open_app', 'Запустить Telegram'],
          ['c3', 'get_weather', 'Поиск погоды'],
          ['c4', 'volume', 'Громкость 30%'],
        ];
        for (const [id, tool, summary] of steps) {
          send({ type: 'tool_started', id, name: tool, summary });
          await wait(300);
          send({ type: 'tool_finished', id, name: tool, ok: true, output: '', elapsed_ms: 300 });
        }
        await say('Открыла почту и Telegram, на улице +3 и пасмурно, звук сделала тише.');
        setState('idle');
        send({ type: 'skill_offer', id: 1, actions: 3 });
        break;
      }
      case 'paused': {
        if (params.has('inchat')) {
          click('.iw');
          await wait(700);
        }
        send({ type: 'user_text', text: 'Расскажи, что нового в мире' });
        await say(REPLY);
        await wait(900);
        // «Стоп»: the reply and her voice end, the pause begins.
        setState('idle');
        send({ type: 'voice_quiet' });
        send({ type: 'pause_changed', paused: true, sleeping: false });
        send({ type: 'remark', kind: 'stop', text: 'Остановилась: ответ, речь. Сама ничего не начну, пока не позовёшь.' });
        if (params.has('addressed')) {
          await wait(4000);
          send({ type: 'pause_changed', paused: false, sleeping: false });
          send({ type: 'remark', kind: 'pause', text: 'Пока была пауза, я пропустила: сценарий «Наушники», напоминание о перерыве.' });
          send({ type: 'user_text', text: 'Мика, продолжим' });
        }
        break;
      }
      case 'attach': {
        click('.iw');
        await wait(1500);
        // A file dragged over the window lights the chat up; the drop goes to Rust, which sends the new list.
        const paths = ['C:\\Users\\me\\Documents\\Таблица продаж.xlsx'];
        void emit('tauri://drag-enter', { paths, position: { x: 400, y: 300 } });
        if (params.has('drop')) break;
        await wait(1500);
        void emit('tauri://drag-drop', { paths, position: { x: 400, y: 300 } });
        await wait(600);
        void emit('attachments-changed', mockAttach([{ kind: 'text', name: 'Таблица продаж.xlsx' }]));
        break;
      }
      case 'companion': {
        // A game fills the screen; now and then she says a short line with a face.
        click('.iw');
        await wait(700);
        send({ type: 'user_text', text: 'Посмотри, как я играю' });
        send({ type: 'tool_started', id: 'comp-1', name: 'settings_set', summary: 'Включить напарника в играх' });
        await wait(300);
        send({ type: 'tool_finished', id: 'comp-1', name: 'settings_set', ok: true, output: 'Готово.', elapsed_ms: 20 });
        await say('Смотрю. Играй, я рядом.');
        setState('idle');
        await wait(1500);
        feel('joy');
        send({ type: 'remark', kind: 'companion', text: 'Красиво ушёл от удара! Ещё чуть-чуть — и босс твой.' });
        await wait(2500);
        feel('worry');
        send({ type: 'remark', kind: 'companion', text: 'Осторожно, здоровья совсем мало — отступи за колонну.' });
        break;
      }
      case 'quick': {
        if (params.has('inchat')) {
          click('.iw');
          await wait(700);
        }
        // «Мика, тише»: one tool call, no model, a short reply.
        send({ type: 'user_text', text: 'Мика, тише' });
        setState('thinking');
        send({ type: 'tool_started', id: 'quick-1', name: 'volume', summary: 'Сделать тише' });
        await wait(300);
        send({ type: 'tool_finished', id: 'quick-1', name: 'volume', ok: true, output: 'Громкость 40% (была 50%).', elapsed_ms: 30, data: { kind: 'volume', level: 40, was: 50 } });
        await say('Громкость 40 %.');
        setState('idle');
        await wait(1500);
        // «Усни»: she falls asleep, the island says so.
        send({ type: 'pause_changed', paused: true, sleeping: true });
        send({ type: 'user_text', text: 'Усни' });
        send({ type: 'remark', kind: 'sleep', text: 'Сплю. Позови по имени.' });
        if (params.has('addressed')) {
          await wait(4000);
          send({ type: 'pause_changed', paused: false, sleeping: false });
          send({ type: 'remark', kind: 'pause', text: 'Пока я спала, я пропустила: реплику «Живости», напоминание о перерыве.' });
          send({ type: 'user_text', text: 'Мика, проснись' });
        }
        break;
      }
      case 'tgvoice':
        // A voice message from Telegram looks like any message; the recognition time stands under the reply.
        click('.iw');
        await wait(700);
        send({ type: 'timing', stage: 'stt', ms: 1840 });
        send({ type: 'user_text', text: 'Какая завтра погода?' });
        setState('thinking');
        feel('think');
        send({ type: 'tool_started', id: 'c1', name: 'get_weather', summary: 'Поиск погоды' });
        await wait(400);
        send({ type: 'tool_finished', id: 'c1', name: 'get_weather', ok: true, output: '', elapsed_ms: 400, data: WEATHER });
        feel('neutral');
        await say(REPLY);
        feel('joy');
        setState('idle');
        break;
      case 'selection':
        emit('mika://ui', { action: 'selection', id: '81', text: params.has('loss')?'Добрый день! Прошу прислать акт на 23 500 ₽ за октябрь до пятницы.':'Добрый день! Прошу прислать акт сверки за октябрь до пятницы.', app: 'outlook.exe' });
        await wait(700);
        send({ type: 'notification', app: 'Telegram', title: 'Аня Смирнова', text: 'Ты будешь на созвоне в шесть?' });
        break;
      case 'control':
        click('.iw');
        await wait(650);
        send({ type: 'user_text', text: 'Полистай чаты Telegram без поиска и найди Алексея Новикова.' });
        setState('thinking');
        send({ type: 'order_updated', order });
        send({ type: 'task_updated', task: { title: order.title, steps: [
          { text: 'Открыть выбранное окно', status: 'done' },
          { text: 'Пролистать список чатов без поиска', status: 'active' },
          { text: 'Сверить имя и аккаунт', status: 'pending' },
        ] } });
        break;
      case 'task': {
        click('.iw');
        await wait(700);
        send({ type: 'user_text', text: 'Разбери загрузки по папкам и найди в интернете, чем открыть .heic' });
        setState('thinking');
        feel('think');
        const steps = ['Посмотреть, что лежит в Загрузках', 'Разложить файлы по папкам по типу', 'Проверить, что всё на месте', 'Найти, чем открыть .heic'];
        const board = (marks: string[], finished = false, ok = false) => ({
          type: 'task_updated',
          task: { title: 'Разобрать загрузки', steps: steps.map((text, i) => ({ text, status: marks[i], ...(i === 0 && marks[0] === 'done' ? { note: '47 файлов' } : {}) })), finished, ok },
        });
        send(board(['active', 'pending', 'pending', 'pending']));
        send({ type: 'tool_started', id: 'c1', name: 'list_folder', summary: 'Посмотреть папку' });
        await wait(500);
        send({ type: 'tool_finished', id: 'c1', name: 'list_folder', ok: true, output: '', elapsed_ms: 120 });
        send(board(['done', 'active', 'pending', 'pending']));
        send({ type: 'tool_started', id: 'c2', name: 'file_batch', summary: 'Файлы пакетом: перенести 44, создать папок 5' });
        await wait(500);
        send({ type: 'tool_finished', id: 'c2', name: 'file_batch', ok: true, output: '', elapsed_ms: 900 });
        send(board(['done', 'done', 'active', 'pending']));
        if (params.has('done')) {
          send(board(['done', 'done', 'done', 'done'], true, true));
          await say('Готово: разложила 44 файла по пяти папкам, а .heic открывает приложение «Фотографии» с расширением HEIF.');
          feel('joy');
          setState('idle');
        }
        break;
      }
      case 'cards':
        click('.iw');
        await wait(700);
        send({ type: 'user_text', text: 'Нарисуй кота и напомни про чайник' });
        send({ type: 'tool_started', id: 'c1', name: 'generate_image', summary: 'Нарисовать картинку' });
        await wait(300);
        send({ type: 'tool_finished', id: 'c1', name: 'generate_image', ok: true, output: '', elapsed_ms: 8200, data: { kind: 'image', path: String.raw`C:\Users\me\Pictures\Mika\cat.png` } });
        await say('Готово, вот твой кот.');
        setState('idle');
        send({ type: 'reminder_fired', id: 1, text: 'Выключить чайник', kind: 'remind', late_s: 0 });
        break;
      case 'events':
        click('.iw');
        await wait(700);
        send({ type: 'user_text', text: 'Когда подключаю наушники — включи музыку' });
        setState('thinking');
        feel('think');
        send({ type: 'tool_started', id: 'c1', name: 'trigger_create', summary: 'Создать сценарий «Наушники»' });
        await wait(300);
        send({ type: 'tool_finished', id: 'c1', name: 'trigger_create', ok: true, output: '', elapsed_ms: 12 });
        feel('neutral');
        await say('Готово. Когда подключишь наушники, включу музыку.');
        setState('idle');
        await wait(600);
        // A scenario run opens like a message of the user, then goes on as any turn.
        send({ type: 'user_text', text: '⚡ Сценарий «Наушники»: подключено звуковое устройство' });
        setState('thinking');
        send({ type: 'tool_started', id: 'c2', name: 'media_control', summary: 'Пауза или продолжить' });
        await wait(300);
        send({ type: 'tool_finished', id: 'c2', name: 'media_control', ok: true, output: '', elapsed_ms: 40 });
        await say('Наушники на месте, включила музыку.');
        setState('idle');
        await wait(600);
        send({ type: 'user_text', text: 'Скажи, когда докачается ubuntu.iso' });
        setState('thinking');
        send({ type: 'tool_started', id: 'c3', name: 'wait_for', summary: 'Сказать, когда «ubuntu.iso» перестанет расти' });
        await wait(200);
        send({ type: 'tool_finished', id: 'c3', name: 'wait_for', ok: true, output: '', elapsed_ms: 8 });
        await say('Хорошо, слежу за файлом. Скажу, когда он докачается.');
        setState('idle');
        await wait(900);
        send({ type: 'remark', kind: 'watch', text: 'Файл «ubuntu.iso» готов: больше не растёт, 4,2 ГБ.' });
        break;
      case 'event_confirm': {
        if (params.has('inchat')) {
          click('.iw');
          await wait(700);
        }
        // `&long`: an instruction of the full 300 characters, to see that none of it is hidden.
        const long = params.has('long');
        const instruction =
          'Поставь музыку на паузу, убавь громкость до 20, сверни все окна, включи режим «Не беспокоить», закрой вкладки с видео в браузере, ' +
          'запиши в заметку «Перерыв» время, когда я отошёл, проверь, идёт ли сборка проекта, и скажи о ней, когда я вернусь, ' +
          'а потом заблокируй компьютер и ничего не трогай до утра';
        const assessment = {
          level: 'medium',
          summary: long ? 'Создать сценарий «Ушёл»' : 'Создать сценарий «Наушники»',
          target: long
            ? `Пауза 1 ч, не больше 3 раз в день. Когда: тебя нет за компьютером 15 мин. Что делать: ${instruction}.`
            : 'Пауза 1 мин, не больше 20 раз в день. Когда: подключено звуковое устройство «sony». Что делать: команда «музыка»: Открой плеер и включи мой плейлист «Работа».',
          reason: 'сценарий запускается сам, когда тебя может не быть рядом; его действия спросят разрешение, как обычно',
          scope: long
            ? 'ушел|user_away||15|instruction:поставь музыку на паузу, убавь громкость до 20, сверни все окна, включи режим «не #5d0c1f7a92b3e641|3600|3'
            : 'наушники|audio_connected|sony|0|command:музыка#1a07cb8d7f493660|60|20',
        };
        send({ type: 'user_text', text: long ? 'Когда я отхожу — приведи всё в порядок' : 'Когда подключаю наушники — включи музыку' });
        send({ type: 'tool_started', id: 'c1', name: 'trigger_create', summary: assessment.summary });
        setState('awaiting_confirm');
        send({ type: 'confirm_requested', id: 1, tool: 'trigger_create', assessment, allow_always: true, timeout_s: 60 });
        break;
      }
      case 'av': {
        click('.iw');
        await wait(700);
        send({ type: 'user_text', text: 'Сожми отпуск.mp4 до 50 МБ и расшифруй интервью' });
        setState('thinking');
        feel('think');
        send({ type: 'tool_started', id: 'c1', name: 'av_info', summary: 'Сведения о «отпуск.mp4»' });
        await wait(200);
        send({
          type: 'tool_finished',
          id: 'c1',
          name: 'av_info',
          ok: true,
          output: 'mp4, 12:31, 245 МБ, H.264 1920×1080, 30 к/с; AAC 48 кГц, стерео',
          elapsed_ms: 180,
        });
        send({ type: 'tool_started', id: 'c2', name: 'video_compress', summary: 'Сжать «отпуск.mp4» (12:31, 245 МБ) до 50 МБ → «отпуск (сжато).mp4»' });
        for (const share of [3, 12, 27, 42]) {
          await wait(250);
          send({ type: 'tool_progress', id: 'c2', share });
        }
        send({ type: 'tool_started', id: 'c3', name: 'av_transcribe', summary: 'Распознать речь из «интервью.m4a» (8:05, 7,4 МБ)' });
        await wait(300);
        send({
          type: 'tool_finished',
          id: 'c3',
          name: 'av_transcribe',
          ok: true,
          output: '',
          elapsed_ms: 41_300,
          data: {
            kind: 'av_files',
            files: [
              { path: String.raw`C:\Users\me\Music\интервью.txt`, bytes: 9_830 },
              { path: String.raw`C:\Users\me\Music\интервью.srt`, bytes: 14_250 },
            ],
          },
        });
        send({ type: 'tool_started', id: 'c5', name: 'av_convert', summary: 'Звук из «концерт.webm» (1:02:03, 412 МБ) → «концерт.mp3»' });
        await wait(200);
        send({
          type: 'tool_finished',
          id: 'c5',
          name: 'av_convert',
          ok: true,
          output: '',
          elapsed_ms: 19_800,
          data: { kind: 'av_files', files: [{ path: String.raw`C:\Users\me\Videos\концерт.mp3`, bytes: 148_900_000, duration_s: 3723.4 }] },
        });
        send({ type: 'tool_started', id: 'c4', name: 'video_gif', summary: 'GIF из «котик.mov», 5 с' });
        await wait(150);
        send({
          type: 'tool_finished',
          id: 'c4',
          name: 'video_gif',
          ok: false,
          output: 'Ошибка: FFmpeg не найден, поэтому с файлом ничего не сделано.',
          elapsed_ms: 4,
          data: { kind: 'ffmpeg_missing' },
        });
        break;
      }
      case 'day':
        click('.iw');
        await wait(700);
        send({ type: 'user_text', text: 'Как прошёл день?' });
        setState('thinking');
        feel('think');
        send({ type: 'tool_started', id: 'c1', name: 'day_summary', summary: 'Собрать итог дня' });
        await wait(300);
        send({ type: 'tool_finished', id: 'c1', name: 'day_summary', ok: true, output: '', elapsed_ms: 40, data: DAY_CARD });
        feel('neutral');
        await say('За компьютером ты сегодня шесть часов двадцать минут, больше всего в VS Code. Закрыл три дела, был на двух встречах. Завтра в 9:30 планёрка — составить план?');
        setState('idle');
        await wait(600);
        send(EVENING_REMARK);
        break;
      case 'costs':
        click('.iw');
        await wait(700);
        send({ type: 'user_text', text: 'Сколько я сегодня потратил?' });
        setState('thinking');
        feel('think');
        send({ type: 'tool_started', id: 'c1', name: 'cost_report', summary: 'Посмотреть расходы на провайдеров' });
        await wait(300);
        send({ type: 'tool_finished', id: 'c1', name: 'cost_report', ok: true, output: '', elapsed_ms: 12, data: COST_CARD });
        feel('neutral');
        await say('Сегодня ушло 12,40 ₽: почти всё на ответы модели, ещё немного на озвучку. До дневного лимита далеко.');
        setState('idle');
        await wait(600);
        send({ type: 'remark', kind: 'cost', text: 'За сегодня потрачено 80,40 ₽ из 100 ₽: это 80% дневного лимита.' });
        break;
      case 'dictation':
        if (params.has('blind')) {
          send({ type: 'remark', kind: 'dictation', text: 'Диктовка: окно впереди в слепой зоне (пароли, вход, банк, оплата). Ничего не записываю и не печатаю.' });
          break;
        }
        emit('mika://ui', { action: 'dictation', phase: 'listening', app: 'winword.exe' });
        setState('listening');
        await wait(2500);
        emit('mika://ui', { action: 'dictation', phase: 'recognising', app: 'winword.exe' });
        setState('thinking');
        await wait(1200);
        emit('mika://ui', { action: 'dictation', phase: 'typing', app: 'winword.exe' });
        await wait(400);
        emit('mika://ui', { action: 'dictation', phase: 'idle', app: '' });
        setState('idle');
        break;
      case 'screen_ask':
        // The page opens the chat itself.
        emit('mika://ui', { action: 'screen_ask', ...SCREEN_ASK_WINDOW });
        // `&gone`: the app throws the picture away after a while, the card leaves by itself.
        if (params.has('gone')) setTimeout(() => emit('mika://ui', { action: 'screen_ask', gone: true }), 3000);
        break;
      case 'bgjob': {
        click('.iw');
        await wait(700);
        send({ type: 'user_text', text: 'Сожми отпуск.mp4 до 50 МБ, а из концерта достань звук' });
        setState('thinking');
        feel('think');
        const compress = 'Сжать «отпуск.mp4» (12:31, 245 МБ) до 50 МБ → «отпуск (сжато).mp4»';
        const sound = 'Звук из «концерт.webm» (1:02:03, 412 МБ) → «концерт.mp3»';
        send({ type: 'tool_started', id: 'c1', name: 'video_compress', summary: compress });
        await wait(200);
        // As in the app: the tool answers with the job as it was submitted, and the job has moved on by then.
        const submitted = putJob({ id: 3, kind: 'video_compress', title: compress, state: 'running', live: false, share: 0 });
        putJob({ ...submitted, share: 2 });
        send({ type: 'tool_finished', id: 'c1', name: 'video_compress', ok: true, output: 'Запущено в фоне: задание №3', elapsed_ms: 40, data: { kind: 'bg_job', job: submitted } });
        send({ type: 'tool_started', id: 'c2', name: 'av_convert', summary: sound });
        await wait(200);
        const waiting = putJob({ id: 4, kind: 'av_convert', title: sound, state: 'queued', live: false, share: 0 });
        send({ type: 'tool_finished', id: 'c2', name: 'av_convert', ok: true, output: 'Запущено в фоне: задание №4', elapsed_ms: 35, data: { kind: 'bg_job', job: waiting } });
        feel('neutral');
        await say('Запустила в фоне, скажу, когда будет готово.');
        setState('idle');
        for (const share of [5, 12, 20, 29, 38, 47, 56, 65, 74, 83, 92, 100]) {
          await wait(400);
          const job = jobs.get(3);
          if (job?.state !== 'running') break;
          if (params.has('fail') && share > 38) {
            const why = 'FFmpeg завершился с ошибкой: Conversion failed! Недописанный файл удалён';
            endJob(job, 'failed', { text: why });
            send({ type: 'remark', kind: 'job', text: `Не получилось: ${compress}. ${why}` });
            break;
          }
          putJob({ ...job, share });
        }
        const first = jobs.get(3);
        if (first?.state === 'running') {
          endJob(first, 'done', {
            text: String.raw`Готово: C:\Users\me\Videos\отпуск (сжато).mp4, 48,7 МБ (было 245 МБ), 12:31, H.264 1280×720.`,
            data: { kind: 'av_files', files: [{ path: String.raw`C:\Users\me\Videos\отпуск (сжато).mp4`, bytes: 51_066_000, duration_s: 751.2 }] },
          });
          send({ type: 'remark', kind: 'job', text: `Готово: ${compress}` });
        }
        // The queue moves on: the second job starts and stays at work, so «Стоп» can be tried on it.
        const next = jobs.get(4);
        if (next?.state === 'queued') putJob({ ...next, state: 'running' });
        for (const share of [6, 15, 24, 33]) {
          await wait(400);
          const job = jobs.get(4);
          if (job?.state !== 'running') break;
          putJob({ ...job, share });
        }
        break;
      }
      case 'folder': {
        click('.iw');
        await wait(700);
        send({ type: 'user_text', text: JOB_ASKS.folderask.user });
        setState('thinking');
        feel('think');
        send({ type: 'tool_started', id: 'c1', name: 'av_folder', summary: FOLDER_TITLE });
        await wait(200);
        const submitted = putJob({ id: 4, kind: 'av_folder', title: FOLDER_TITLE, state: 'running', live: false, share: 0, note: '1 из 12: день1.mp4' });
        send({ type: 'tool_finished', id: 'c1', name: 'av_folder', ok: true, output: 'Запущено в фоне: задание №4', elapsed_ms: 60, data: { kind: 'bg_job', job: submitted } });
        feel('neutral');
        await say('Запустила в фоне: двенадцать видео, скажу, когда закончу.');
        setState('idle');
        // The seventh file fails: it is skipped and named at the end.
        const made: { path: string; bytes: number; duration_s: number }[] = [];
        for (let i = 1; i <= 12; i += 1) {
          await wait(500);
          const job = jobs.get(4);
          if (job?.state !== 'running') break;
          if (i !== 7) made.push({ path: `${FOLDER_OUT}\\день${i}.mp4`, bytes: 38_000_000 + i * 1_300_000, duration_s: 205 + i * 6 });
          partial.set(4, { text: `Готово ${made.length} из 12: результаты в ${FOLDER_OUT}.`, data: { kind: 'av_files', files: [...made] } });
          if (i < 12) putJob({ ...job, share: Math.floor((i * 100) / 12), note: `${i + 1} из 12: день${i + 1}.mp4` });
        }
        const last = jobs.get(4);
        if (last?.state === 'running') {
          endJob({ ...last, share: 100 }, 'done', {
            text: `Готово 11 из 12: результаты в ${FOLDER_OUT}. Не получилось: день7.mp4 — FFmpeg завершился с ошибкой: Invalid data found when processing input`,
            data: { kind: 'av_files', files: made },
          });
          send({ type: 'remark', kind: 'job', text: `Готово: ${FOLDER_TITLE}` });
        }
        break;
      }
      case 'rec':
        // The recording runs already (see `bg_jobs_list`): the red dot on the island, the card in the chat.
        if (params.has('inchat')) {
          click('.iw');
          await wait(700);
        }
        // Rust sends the time once a second, or why the recording stands still; the card itself counts nothing.
        for (let tick = 1, recorded = 2; jobs.get(5)?.state === 'running'; tick += 1) {
          await wait(1000);
          const job = jobs.get(5);
          if (job?.state !== 'running') break;
          // A window with a password came to the front for two seconds.
          const paused = tick === 4 || tick === 5;
          if (!paused) recorded += 1;
          if (params.has('done') && recorded > 7) {
            await saveRecording(5);
            break;
          }
          putJob({ ...job, share: Math.floor(recorded / 18), note: paused ? 'пауза: на экране окно из слепой зоны' : `${clock(recorded)} из 30:00` });
        }
        break;
      case 'folderask':
      case 'recask': {
        if (params.has('inchat')) {
          click('.iw');
          await wait(700);
        }
        const ask = scenario === 'recask' && params.has('ofwindow') ? REC_WINDOW_ASK : JOB_ASKS[scenario];
        send({ type: 'user_text', text: ask.user });
        send({ type: 'tool_started', id: 'c1', name: ask.tool, summary: ask.assessment.summary });
        setState('awaiting_confirm');
        if (ask.assessment.level === 'high') feel('worry');
        send({ type: 'confirm_requested', id: 1, tool: ask.tool, assessment: ask.assessment, allow_always: ask.assessment.level !== 'high', timeout_s: 60 });
        break;
      }
      case 'research': {
        click('.iw');
        await wait(700);
        send({ type: 'user_text', text: `Разберись, ${RESEARCH_QUESTION.charAt(0).toLowerCase()}${RESEARCH_QUESTION.slice(1)}` });
        setState('thinking');
        feel('think');
        send({ type: 'tool_started', id: 'r1', name: 'deep_search', summary: `Глубокий поиск: «${RESEARCH_QUESTION}»` });
        for (const share of [5, 13, 25, 40, 62, 85, 96]) {
          await wait(350);
          send({ type: 'tool_progress', id: 'r1', share });
        }
        // `&fail` is read only here.
        if (params.has('fail')) {
          send({
            type: 'tool_finished',
            id: 'r1',
            name: 'deep_search',
            ok: false,
            output: 'Ошибка: поиск ничего не нашёл: поисковик не вернул результатов',
            elapsed_ms: 9100,
          });
          await say('Поиск ничего не вернул: похоже, поисковик просит проверку. Попробуем чуть позже?');
          feel('worry');
          setState('idle');
          break;
        }
        const report = params.has('partial') ? { ...RESEARCH_REPORT, limits: ['time'], sources: 3 } : RESEARCH_REPORT;
        send({ type: 'tool_finished', id: 'r1', name: 'deep_search', ok: true, output: '', elapsed_ms: 143000, data: report });
        await say('Готово. Коротко: для дома 120 м² «воздух-вода» дешевле в установке, а «грунт-вода» экономнее в морозы. Отчёт со ссылками лежит в «Документы\\Mika\\Research».');
        feel('joy');
        setState('idle');
        break;
      }
      case 'research_ask': {
        if (params.has('inchat')) {
          click('.iw');
          await wait(700);
        }
        const assessment = researchAssessment(params.has('high'));
        send({ type: 'user_text', text: `Разберись, ${RESEARCH_QUESTION.charAt(0).toLowerCase()}${RESEARCH_QUESTION.slice(1)}` });
        send({ type: 'tool_started', id: 'r1', name: 'deep_search', summary: assessment.summary });
        setState('awaiting_confirm');
        if (assessment.level === 'high') feel('worry');
        send({ type: 'confirm_requested', id: 1, tool: 'deep_search', assessment, allow_always: assessment.level !== 'high', timeout_s: 60 });
        break;
      }
      case 'documentsaccess': {
        if (params.has('inchat')) {
          click('.iw');
          await wait(700);
        }
        const assessment = {
          permission: 'documents', level: 'medium',
          summary: 'Поискать в документах',
          target: String.raw`D:\Отчёты\2026\Декабрь`,
          reason: 'До конца поручения Мика сможет читать документы в этой папке и её подпапках. Доступ к облаку настраивается отдельно.',
          scope: '*',
        };
        setState('awaiting_confirm');
        send({ type: 'confirm_requested', id: 1, tool: 'docs_search', assessment, allow_always: false, timeout_s: 60 });
        break;
      }
      case 'inboxaccess': {
        if (params.has('inchat')) {
          click('.iw');
          await wait(700);
        }
        const assessment = {
          permission: 'inbox', level: 'medium',
          summary: 'Показать во «Входящих» чат «Алексей Новиков» аккаунта «Работа»?',
          target: 'Telegram',
          reason: 'Только чтение до паузы или конца поручения. Можно отозвать в разрешениях.',
          scope: '*',
        };
        setState('awaiting_confirm');
        send({ type: 'confirm_requested', id: 1, tool: 'inbox_read', assessment, allow_always: false, timeout_s: 60 });
        break;
      }
      case 'trustaccess':
      case 'sendaccess': {
        if (params.has('inchat')) {
          click('.iw');
          await wait(700);
        }
        const trust = scenario === 'trustaccess';
        const assessment = trust ? {
          permission: 'cloud', level: 'medium', scope: '*',
          summary: uiText('confirm.chatTitle'),
          target: [routes.chat, uiText('confirm.chatText') + uiText('confirm.chatTime') +
            uiText('confirm.chatSettings') + uiText('confirm.chatVolume') + uiText('confirm.chatStatus'),
            routes.speech, uiText('confirm.chatSpeech')].join('\n'),
          reason: uiText('confirm.trustLimits'),
        } : {
          level: 'high', scope: 'telegram', summary: 'Отправить текст в Telegram для «Анна Орлова»?',
          target: 'Telegram.exe · Telegram\n«Встречаемся в 18 часов?»',
          reason: uiText('confirm.sendAccess'),
        };
        setState('awaiting_confirm');
        send({ type: 'confirm_requested', id: 1, tool: trust ? 'chat_trust' : 'messenger_send',
          assessment, allow_always: trust, timeout_s: 60 });
        break;
      }
      case 'cloudaccess':
        if (params.has('inchat')) {
          click('.iw');
          await wait(700);
        }
        askForTransfer();
        break;
      case 'windowaccess':
      case 'focusaccess': {
        if (params.has('inchat')) {
          click('.iw');
          await wait(700);
        }
        const focus = scenario === 'focusaccess';
        const tool = focus ? 'desktop_focus' : 'ui_read';
        const assessment = {
          permission: focus ? 'focus' : 'window',
          level: focus ? 'medium' : 'low',
          summary: focus ? 'Разрешить мышь, клавиатуру и переключение окон?' : 'Прочитать окно',
          target: 'Telegram · Telegram.exe',
          reason: focus
            ? 'Для прокрутки нужна мышь. Твой ввод поставит меня на паузу. Дважды Esc — остановить.'
            : 'Разрешить работу только в этом окне до конца поручения. Для мыши и фокуса спрошу отдельно.',
          scope: 'telegram.exe',
        };
        send({ type: 'user_text', text: 'Полистай чаты Telegram без поиска.' });
        setState('awaiting_confirm');
        send({ type: 'confirm_requested', id: 1, tool, assessment, allow_always: false, timeout_s: 60 });
        break;
      }
      case 'confirm':
      case 'sysinfo':
      case 'high':
      case 'long': {
        if (params.has('inchat')) {
          click('.iw');
          await wait(700);
        }
        const assessment = ASSESSMENTS[scenario];
        send({ type: 'user_text', text: 'Почисти загрузки' });
        send({ type: 'tool_started', id: 'c1', name: 'run_shell', summary: assessment.summary });
        setState('awaiting_confirm');
        if (assessment.level === 'high') feel('worry');
        send({ type: 'confirm_requested', id: 1, tool: 'run_shell', assessment, allow_always: assessment.level !== 'high', timeout_s: 60 });
        break;
      }
      case 'settings':
      case 'journal': {
        click('.iw');
        await wait(500);
        // `&notice`: the chat stays, with the notice of a run that was cut short.
        if (scenario === 'journal' && params.has('notice')) break;
        click('[data-chat-settings]');
        await wait(500);
        const page =scenario === 'journal' ? 'journal' : params.get('page');
        if (page) {
          const pages = ['persona', 'providers', 'permissions', 'tools', 'project', 'memory', 'extensions', 'voice', 'island', 'hotkeys', 'costs', 'journal', 'general'];
          click(`.side nav button:nth-child(${pages.indexOf(page) + 1})`);
          if (params.has('ask')) askForTransfer();
        }
        break;
      }
      default:
        break;
    }
  }, 400);
}

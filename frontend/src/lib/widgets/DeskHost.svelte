<script lang="ts">
  import { onMount,untrack } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { games } from '../games/session.svelte';
  import { card } from '../games/game';
  import { papers } from '../papers/session.svelte';
  import { reportCard } from '../papers/report';
  import { desk } from './board.svelte';
  import { t } from '../i18n';
  import { inbox } from './inbox.svelte';
  import { compact } from './inbox';
  import { graph } from './load.svelte';
  import { statsCard } from './load';
  import { music } from './player.svelte';
  import { playingCard } from './player';
  import { reference } from './reference.svelte';
  import { referenceReadings } from './reference';
  import { planner } from './planner.svelte';
  import { dayReading } from './day';
  import { personal } from './editor.svelte';
  import { render } from './editor';
  import { readingText } from './field';
  import { activeRun } from './results';
  import { jobFeed } from '../widgetFeed';
  import {starts} from '../flows/starts.svelte';
  import { widgetStatus, widgetVisible } from '../widget';
  import { jobStateKey } from '../bgjobs';
  import type { TaskView } from '../task';
  import { isKey, type WidgetKey, type Snapshot } from './catalog';

  let {task,idle,onreveal}:{
    task:TaskView|null; onreveal:(key:WidgetKey)=>void;
    idle:{weather:{temp:number;text:string}|null;reminder:{due_at:number;text:string}|null;track:{title:string;artist:string}|null}
  }=$props();

  $effect(()=>{
    desk.known=$jobFeed.ready;
    if($jobFeed.ready) desk.quiet=$jobFeed.masked;
  });

  $effect(()=>{
    const show=!desk.masked;
    untrack(()=>{starts.mask();if(show)void starts.read()});
    if(!show)untrack(()=>{games.hide();void papers.end()});
    const p=desk.current;
    untrack(()=>{personal.show(p,show);planner.show(show);inbox.setAllowed(show);});
  });
  $effect(()=>{
    const active=!desk.masked && desk.visible.some(w=>w.key==='rates'||w.key==='weather');
    untrack(()=>reference.show(active));
  });
  $effect(()=>{
    const masked=desk.masked;
    const active=!masked&&(music.open||desk.visible.some(w=>w.key==='player'));
    untrack(()=>{if(masked)music.close();music.show(active);});
  });
  $effect(()=>{
    const visible=desk.known&&!desk.busy&&(graph.open||desk.visible.some(w=>w.key==='load'));
    const quiet=desk.quiet;
    untrack(()=>graph.show(visible,quiet));
  });
  $effect(()=>{if(!desk.keepPin)untrack(()=>desk.keeper.stop());});
  const readings=$derived.by(()=>{
    const table:Partial<Record<WidgetKey,Snapshot>>={};
    if(graph.view)table.load=statsCard(graph.view,planner.now);
    if(desk.masked) return table;
    const game=card(games);
    if(game)table.game=game;
    const report=reportCard(papers);
    if(report)table.report=report;
    if(inbox.data)table.inbox=compact(inbox.data.view);
    const profile=desk.profiles;
    if(profile&&!profile.quiet){
      table.places={status:'live',headline:t("board."+profile.primary as "board.work"|"board.play"),
        lines:[t("places.count",{n:profile.names.length})]};
    }
    if(planner.view)Object.assign(table,dayReading(planner.view,planner.now));
    else for(const key of ['today','todos','time','notes'] as const) table[key]={status:'offline'};
    if(idle.weather) table.weather={status:'live',headline:idle.weather.temp+' °C',lines:[idle.weather.text]};
    if(reference.value)Object.assign(table,referenceReadings(reference.value,planner.now,reference.code,reference.online));
    table.player=music.view?playingCard(music.view.players):music.error?{status:'offline'}:idle.track?{status:'live',headline:idle.track.title,lines:[idle.track.artist]}:{status:'empty'};
    table.orders=task?{status:'live',headline:task.title,lines:task.order?[t(`task.phase.${task.order.phase}`)]:[]}:{status:'empty'};
    const first=desk.fields[0];
    if(first)table.region={status:'live',headline:readingText(first),lines:desk.fields.slice(1).map(readingText),progress:desk.fields.find(f=>f.kind==='percent')?.amount as number|undefined};
    table.quick={status:'live',headline:t('home.pc'),lines:[t('home.docs'),t('home.code')]};
    const latest=activeRun($jobFeed);
    const job=latest&&widgetVisible(latest,false,false);
    if(job){
      const status=widgetStatus(latest);
      const counts=job.mark?.counts;
      const state=status==='incomplete'||status==='partial'?t(`job.status.${status}`):t(jobStateKey({...job,state:status==='failed'?'failed':job.state}));
      table.runs={status:'live',headline:job.title,lines:[state,...(counts?[t('job.counts',{passed:counts.passed,total:counts.total})]:[])],progress:job.share};
    }else table.runs={status:latest||!$jobFeed.online?'offline':'empty'};
    for(const key of Object.keys(table) as WidgetKey[]){
      const design=personal.active(key)?.design;
      if(design)table[key]=render(design,table[key]!,desk.fields,graph.view?.history.at(-1)?.data);
    }
    return table;
  });

  $effect(()=>{personal.run=Math.max(0,...Object.keys($jobFeed.runs).map(Number))||null;});
  $effect(()=>{desk.readings=readings;});
  let serial=0;
  let pending=false;
  let again=false;
  let last:string|null=null;
  const epoch=Date.now();
  let views=$derived(desk.visible.filter(w=>w.pinned).map(entry=>({entry,projection:desk.project(entry.key)})));
  async function publish(next:string) {
    if (pending) {again=true;return;}
    if (next==='[]' && last==='') return;
    pending=true;
    const rows=JSON.parse(next);
    last=next;
    try{
      await invoke('desk_sync',{epoch,seq:++serial,rows});
      if(!rows.length) last='';
    }catch {desk.failure='board.pinError';}
    finally{
      pending=false;
      if(again){again=false;void publish(JSON.stringify(views));}
    }
  }
  $effect(()=>{
    const json=JSON.stringify(views);
    if(json!==last) void publish(json);
  });

  onMount(()=>{
    const proof=setInterval(()=>{if(!desk.masked){papers.pulse(Date.now());games.pulse(Date.now())}},800);
    const orders=listen<{type:string;order?:{task_id:number;phase:string}}>('mika://event',({payload:e})=>{
      if(e.type==='order_updated'&&e.order&&['completed','failed','stopped','paused'].includes(e.order.phase))desk.keeper.stop(e.order.task_id);
    });
    const alerts=listen<Parameters<typeof personal.receive>[0]>('mika://widget-signal',e=>personal.receive(e.payload));
    const changed=listen('inbox-changed',()=>void inbox.sync(true));
    const clock=setInterval(()=>{
      const now=Math.floor(Date.now()/1000);
      const wake=Math.abs(now-planner.now)>5;
      planner.now=now;
      void desk.keeper.tick(Date.now(),desk.current,desk.keepPin);
      reference.alarm(now);
      inbox.poll(now);
      music.poll();
      graph.poll(!document.hidden||desk.visible.some(w=>w.key==='load'&&w.pinned));
      if(wake||now%15===0)void planner.refresh();
    },1000);
    const connectivity=()=>reference.changed();
    window.addEventListener('online',connectivity);
    window.addEventListener('offline',connectivity);
    const readProfile=()=>void desk.profile().catch(()=>desk.profiles=null);
    readProfile();
    const notice=listen<{action:string}>('mika://ui',e=>{
      if(e.payload.action==='day_refresh')void planner.refresh();
      if(e.payload.action==='settings_changed'){readProfile();void personal.read();reference.changed();}
    });
    const every=setInterval(()=>{
      desk.moment=Date.now();
      if(views.length||last) void publish(JSON.stringify(views));
    },3000);
    const off=listen<{key:unknown;action:string;x?:number;y?:number}>('mika://desk',e=>{
      const {action,key,x,y}=e.payload;
      if(!isKey(key)||!desk.visible.some(p=>p.pinned&&p.key===key))return;
      if(action==='move'&&typeof x==='number'&&typeof y==='number') desk.place({type:'patch',key,x,y});
      if(action==='unpin') desk.place({type:'patch',key,pinned:false});
      if(action==='show') onreveal(key);
    });
    return ()=>{games.hide();clearInterval(proof);void papers.end();desk.keeper.stop();void orders.then(stop=>stop());personal.show('work',false);void alerts.then(stop=>stop());inbox.setAllowed(false);void changed.then(stop=>stop());window.removeEventListener('online',connectivity);window.removeEventListener('offline',connectivity);reference.show(false);music.show(false);graph.show(false,false);clearInterval(clock);void notice.then(stop=>stop());planner.show(false);clearInterval(every);void off.then(stop=>stop());};
  });
</script>

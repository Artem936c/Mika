import type {Step} from './demo';
export const kinds=['month','number','switch','text','list','files','folder','file','selection','window','chat','build'] as const;
export type Kind=typeof kinds[number];
export const jobs={
  report:['files','month'], verify:['file','month'], save:['folder'], present:[],
  shorten:['selection'], apply:['selection'], inspect:['files'], scroll:['window'], search:['window'],
  read:['file'], show:['text'], sum:['list'], check_build:['build'], read_log:['build'],
  draft_voice:['chat','text'], send:['chat']
} as const satisfies Record<string,readonly Kind[]>;
export type Job=keyof typeof jobs;
export const checks=['available','matches','not_empty','complete','found','enabled'] as const;
export const signals=['build','visible','created'] as const;
export type Test=typeof checks[number];
export type Signal=typeof signals[number];
export type Version={id:number;revision:number};
export type Link={version:Version;bindings:Record<string,string>};
export type Op=
 |{kind:'do';job:Job;args:string[]}
 |{kind:'element';step:Step;window:string;value:string|null}
 |{kind:'ask';input:string}
 |{kind:'check';input:string;test:Test}
 |{kind:'wait';input:string;seconds:number;signal:Signal}
 |{kind:'repeat';job:'scroll'|'inspect';input:string;seconds:number;limit:number;until:'found'|'complete'}
 |{kind:'call';link:Link}
 |{kind:'parallel';lanes:Link[]}
 |{kind:'legacy';key:string;index:number;tool:string;args:string[]};
export type Node={id:string;label:string;op:Op;next:string;fallback:string};
export type Param={id:string;name:string;kind:Kind;preset:string|null};
export type Flow={v:1;name:string;phrase:string;no_search:boolean;first:string;params:Param[];nodes:Node[]};
export type Head={version:Version;name:string;phrase:string;count:number;changed:number};
export type Port='flow'|'first'|'next'|'fallback'|'input'|'op'|'parameter';
export type Issue={step:string;port:Port;reason:string};
export type Plan={errors:Issue[];paths:string[][];effects:{step:string;effects:string[]}[];cost:number};
export const canSet=(k:Kind)=>['month','switch','number','text','list'].includes(k);
export const signalKind=(s:Signal):Kind=>s==='build'?'build':s==='visible'?'window':'file';
export const key=(n:number)=>'s'+n;
export const def=(kind:Kind,id:string,name:string,preset:string|null=null):Param=>({kind,id,name,preset});
export const blank=():Flow=>({v:1,name:'',phrase:'',no_search:false,first:'',params:[],nodes:[]});
export function linear(name:string,params:Param[],ops:Op[]):Flow{
  const nodes=ops.map((op,i):Node=>({id:key(i+1),label:'',op,next:i===ops.length-1?'end':key(i+2),fallback:'stop'}));
  return {...blank(),name,first:nodes[0]?.id??'',params,nodes};
}

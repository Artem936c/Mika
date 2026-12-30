<script lang="ts">
 import {w} from './paper';
 import {needed,type Approved,type Field} from './pdf';

 let {items,cells,busy,focused,change,focus}:{
   items:{field:Field;index:number}[];cells:Approved[];busy:boolean;focused:number;
   change:(n:number,value:string,cell?:number)=>void;focus:(n:number)=>void
 }=$props();
 const label=(key:string,values?:Record<string,string|number>)=>w('pdf.'+key,values);
 function link(n:number,field:Field,value:string){
   const i=Number(value);
   if(!value||!cells[i])return change(n,field.value);
   change(n,cells[i].compact??cells[i].value,i)
 }
</script>
<div class="controls">
  <h3>{label('fields',{count:items.length})}</h3>
  {#each items as {field,index}}
    {@const missing=needed(field)}
    <fieldset class:focused={focused===index} disabled={busy||field.readonly}>
      <legend class:paper-alert={missing}>{field.name}{field.required?' *':''}</legend>
      {#if field.kind==='text'}
        <input data-pdf-field={index} aria-label={field.name} autocomplete="off" spellcheck="false" maxlength={field.limit}
          value={field.value} required={field.required} aria-invalid={missing}
          onfocus={()=>focus(index)} oninput={e=>change(index,e.currentTarget.value)}/>
        {#if cells.length&&!field.readonly}
          <label class="link">{label('fromScan')}
            <select data-pdf-link={index} value={field.cell===undefined?'':String(field.cell)}
              onfocus={()=>focus(index)} onchange={e=>link(index,field,e.currentTarget.value)}>
              <option value="">{label('manual')}</option>
              {#each cells as item,c}
                <option value={String(c)}>{item.value}{item.compact?' → '+item.compact:''} · {label('cell',{page:item.page,row:item.row,column:item.column})}</option>
              {/each}
            </select>
          </label>
        {/if}
      {:else if field.kind==='check'}
        <label class="choice">
          <input data-pdf-field={index} type="checkbox" checked={field.value!=='Off'} required={field.required}
            onfocus={()=>focus(index)} onchange={e=>change(index,e.currentTarget.checked?field.options[0].value:'Off')}/>
          {field.name}
        </label>
      {:else if field.kind==='radio'}
        <div class="choices">
         {#each field.options as option,i}
           <label class="choice">
             <input type="radio" data-pdf-radio={index+'-'+i} name={'pdf-radio-'+index} checked={field.value===option.value}
               onfocus={()=>focus(index)} onchange={()=>change(index,option.value)}/>
             {option.label}
           </label>
         {/each}
        </div>
      {:else}
        <select data-pdf-field={index} value={field.value} aria-label={field.name} required={field.required}
          onfocus={()=>focus(index)} onchange={e=>change(index,e.currentTarget.value)}>
          <option value="" disabled={field.required}>{label('missing')}</option>
          {#each field.options as option}<option value={option.value}>{option.label}</option>{/each}
        </select>
      {/if}
      {#if missing}<small class="paper-alert">{label('mandatory')}</small>{/if}
    </fieldset>
  {/each}
</div>
<style>
 .controls{display:grid;gap:7px}
 fieldset{min-width:0;border:1px solid var(--line);border-radius:12px;margin:0;padding:7px 10px 10px}
 fieldset.focused{border-color:var(--accent);background:var(--glow)}
 legend{font-size:13px;font-weight:700;padding:0 4px;max-width:100%}
 .controls fieldset :is(input,select){font-weight:540;font-size:14px;min-height:34px;padding:6px 9px}
 .link{margin-top:6px;color:var(--sub);font-size:11px}
 .choices{display:flex;gap:10px;flex-wrap:wrap}
 .controls .choice{display:flex;align-items:center;gap:7px}
 .controls .choice input{width:17px;height:17px;min-height:0;accent-color:var(--accent);margin:0}
 small{display:block;margin:5px 0 0}
</style>

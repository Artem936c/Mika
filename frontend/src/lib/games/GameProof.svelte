<script lang="ts">
  import {g,proof,type Evidence} from './game';
  let {evidence,seconds}:{evidence:Evidence;seconds:number}=$props();
  const p=$derived(evidence.probe);
</script>

<div class="evidence" data-game-proof={evidence.ticket===null?'verified':'pending'}>
  <div class="surface" aria-hidden="true">
    <div class="area" style:left={p.x+'%'} style:top={p.y+'%'} style:width={p.w+'%'} style:height={p.h+'%'}>
      <i style:left={evidence.x+'%'} style:top={evidence.y+'%'}></i>
    </div>
  </div>
  <div>{proof(evidence)}<div class="seconds">{g('left',{n:seconds})}</div></div>
</div>

<style>
  .evidence{display:flex;align-items:center;gap:12px;font-size:13px;line-height:1.45;color:#e8e1ff}
  .seconds{font-variant-numeric:tabular-nums;font-size:12px;color:#ded0ff;margin-top:4px}
  .surface{position:relative;flex:none;width:96px;height:54px;border:1px solid #c0b4f96e;border-radius:6px;background:#100f2077}
  .area{position:absolute;background:#b49fea4d;box-shadow:0 0 0 1px #cdbaff;border-radius:2px}
  i{display:block;position:absolute;transform:translate(-50%,-50%);width:6px;height:6px;background:#fff4cf;
    box-shadow:0 0 0 3px #edc8894d,0 0 14px #ffc661;border-radius:50%}
</style>

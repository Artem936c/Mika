<script lang="ts">
 import {w} from './paper';
 import type {Outline} from './author';
 let {doc}:{doc:Outline}=$props();
</script>

<section class="word-page" class:monthly={doc.kind==='monthly'} data-word-page aria-label={w('wordPaper')}>
 <div>{doc.heading}</div>
 <h3>{doc.lead}</h3>
 <p>{doc.summary}</p>
 <h4>{doc.section}<sup>1</sup></h4>
 <div class="word-overflow">
   <table>
     <thead><tr>{#each doc.rows[0] as h}<th scope="col">{h}</th>{/each}</tr></thead>
     <tbody>{#each doc.rows.slice(1) as row}<tr>{#each row as cell}<td>{cell}</td>{/each}</tr>{/each}</tbody>
   </table>
 </div>
 <h4>{doc.detail_title}</h4>
 <p>{doc.detail}</p>
 <footer><sup>1</sup> {doc.footnote}</footer>
</section>

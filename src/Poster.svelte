<script lang="ts">
  import {platform} from './media';
  export let id:string;
  export let thumbnail:string|undefined=undefined;
  export let large=false;
  let failed='';
  $: src=/^[\w-]{11}$/.test(id)?'https://i.ytimg.com/vi/'+id+'/hqdefault.jpg':thumbnail;
</script>

{#if src&&src!==failed}
  {#key src}
    <img class:thumb={large} {src} alt="" referrerpolicy="no-referrer" on:error={event=>failed=event.currentTarget.getAttribute('src')||''}>
  {/key}
{:else if !large}
  <span class="poster-label">{platform(id)}</span>
{/if}

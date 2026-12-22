<script lang="ts">
  let { size = 30 }: { size?: number } = $props();
</script>

<span>
  <img src="/favicon.svg" width={size} height={size} alt="" />
  Obsidian MCP
</span>

<style>
  span {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    color: inherit;
    font-size: 17px;
    font-weight: 600;
    letter-spacing: -.025em;
    white-space: nowrap;
  }
</style>

<script lang="ts">
  interface Props {
    size?: number;
    showWordmark?: boolean;
    class?: string;
  }

  let { size = 36, showWordmark = true, class: className = '' }: Props = $props();
  const uid = $props.id();
  const gradientId = `om-logo-${uid.replace(/[^a-zA-Z0-9_-]/g, '')}`;
</script>

<span class="logo {className}" style={`--logo-size: ${size}px`}>
  <svg class="logo-mark" viewBox="0 0 40 40" width={size} height={size} aria-hidden="true">
    <defs>
      <linearGradient id={gradientId} x1="5" y1="4" x2="35" y2="38" gradientUnits="userSpaceOnUse">
        <stop stop-color="#3ee0a1" />
        <stop offset="1" stop-color="#047857" />
      </linearGradient>
    </defs>
    <rect width="40" height="40" rx="11.5" fill={`url(#${gradientId})`} />
    <rect x="0.75" y="0.75" width="38.5" height="38.5" rx="10.8" fill="none" stroke="rgba(255,255,255,.28)" stroke-width="1.2" />
    <path
      d="M12.2 10.6h9.2l6 6v12.8a1.6 1.6 0 0 1-1.6 1.6H12.2a1.6 1.6 0 0 1-1.6-1.6V12.2a1.6 1.6 0 0 1 1.6-1.6Z"
      fill="none"
      stroke="#fff"
      stroke-width="2.1"
      stroke-linejoin="round"
    />
    <path d="M21.4 10.6v6h6" fill="none" stroke="#fff" stroke-width="2.1" stroke-linejoin="round" />
    <path d="M15 21.8h8.2M15 26.1h5.4" stroke="#fff" stroke-width="2.1" stroke-linecap="round" />
  </svg>
  {#if showWordmark}
    <span class="logo-word"><span class="logo-name">Obsidian</span> <span class="logo-tag">MCP</span></span>
  {/if}
</span>

<style>
  .logo {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .logo-mark {
    display: block;
    flex: 0 0 auto;
    border-radius: calc(var(--logo-size) * 0.285);
    filter: drop-shadow(0 6px 14px rgba(5, 150, 105, 0.3));
  }

  .logo-word {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    white-space: nowrap;
  }

  .logo-name {
    color: var(--text);
    font-size: 15.5px;
    font-weight: 670;
    letter-spacing: -0.025em;
  }

  .logo-tag {
    display: inline-flex;
    align-items: center;
    height: 20px;
    padding: 0 6px;
    border: 1px solid rgba(139, 123, 247, 0.28);
    border-radius: 6px;
    background: rgba(139, 123, 247, 0.14);
    color: var(--accent-bright);
    font-size: 9.5px;
    font-weight: 750;
    letter-spacing: 0.08em;
    line-height: 1;
  }
</style>

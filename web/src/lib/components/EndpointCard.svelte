<script lang="ts">
  import type { Status } from '../api';
  import CopyButton from './CopyButton.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    status: Status;
  }

  let { status }: Props = $props();

  const baseOrigin = $derived(
    (status.origin || (typeof window !== 'undefined' ? window.location.origin : '')).replace(/\/+$/, ''),
  );
  const mcpUrl = $derived(`${baseOrigin}/mcp`);

  const notesLabel = $derived((Number.isFinite(status.notes) ? status.notes : 0).toLocaleString('en-US'));

  const syncTone = $derived.by(() => {
    const sync = status.sync.toLowerCase();
    if (/(error|fail|offline|disconnect|unauth|denied)/.test(sync)) return 'error';
    if (/(sync(ing)?|index(ing)?|starting|pending|connect(ing)?|progress|queued|setup|not connected|not configured)/.test(sync)) {
      return 'working';
    }
    return 'ok';
  });
</script>

<section class="endpoint-card" aria-labelledby="endpoint-title">
  <div class="endpoint-inner">
    <div class="endpoint-top">
      <div class="endpoint-copy">
        <div class="endpoint-kicker">
          <span class="kicker-dot"></span>
          MCP endpoint
        </div>
        <h2 id="endpoint-title">Connect your AI tools</h2>
        <p class="endpoint-desc">
          Point any MCP-compatible client at this URL. Access is controlled by scoped grants or OAuth consent.
        </p>

        <div class="url-box">
          <span class="url-icon"><Icon name="globe" size={17} /></span>
          <code class="mcp-url">{mcpUrl}</code>
          <CopyButton value={mcpUrl} label="Copy URL" ariaLabel="Copy MCP URL" />
        </div>
      </div>

      <div class="endpoint-art" aria-hidden="true">
        <span class="orbit orbit-1"></span>
        <span class="orbit orbit-2"></span>
        <span class="orbit orbit-3"></span>
        <span class="orbit-node node-1"></span>
        <span class="orbit-node node-2"></span>
        <span class="orbit-core"><Icon name="server" size={23} /></span>
      </div>
    </div>

    <div class="endpoint-stats">
      <div class="stat">
        <div class="stat-label"><Icon name="file-text" size={14} /> Notes indexed</div>
        <div class="stat-value" title={`${status.notes} notes`}>{notesLabel}</div>
        <div class="stat-foot">Searchable in your vault</div>
      </div>

      <div class="stat">
        <div class="stat-label"><Icon name="refresh" size={14} /> Sync status</div>
        <div class="sync-line">
          <span class="sync-dot {syncTone}"></span>
          <span class="sync-value" title={status.sync}>{status.sync || 'unknown'}</span>
        </div>
        <div class="stat-foot">Live server state</div>
      </div>

      <div class="stat">
        <div class="stat-label"><Icon name="key" size={14} /> Active grants</div>
        <div class="stat-value" title={`${status.grants.length} grants`}>{status.grants.length}</div>
        <div class="stat-foot">Keys and OAuth approvals</div>
      </div>
    </div>
  </div>
</section>

<style>
  .endpoint-card {
    position: relative;
    overflow: hidden;
    padding: 28px;
    background:
      linear-gradient(135deg, rgba(30, 27, 58, 0.9) 0%, rgba(15, 17, 29, 0.95) 48%, rgba(11, 24, 25, 0.92) 100%);
    border: 1px solid rgba(255, 255, 255, 0.095);
    border-radius: 24px;
    box-shadow:
      0 34px 80px -40px rgba(0, 0, 0, 0.9),
      inset 0 1px 0 rgba(255, 255, 255, 0.06);
  }

  .endpoint-card::before {
    content: '';
    position: absolute;
    top: -220px;
    right: -90px;
    width: 460px;
    height: 460px;
    border-radius: 50%;
    background: radial-gradient(circle, rgba(139, 123, 247, 0.26), transparent 66%);
    pointer-events: none;
  }

  .endpoint-card::after {
    content: '';
    position: absolute;
    inset: 0;
    background-image: radial-gradient(rgba(255, 255, 255, 0.11) 1px, transparent 1px);
    background-size: 22px 22px;
    mask-image: linear-gradient(115deg, transparent 42%, black 100%);
    opacity: 0.36;
    pointer-events: none;
  }

  .endpoint-inner {
    position: relative;
    z-index: 1;
  }

  .endpoint-top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 24px;
  }

  .endpoint-copy {
    min-width: 0;
    flex: 1;
  }

  .endpoint-kicker {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    color: #c1b8ff;
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.13em;
    line-height: 1.4;
    text-transform: uppercase;
  }

  .kicker-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--emerald);
    box-shadow: 0 0 0 4px rgba(52, 211, 153, 0.13);
  }

  .endpoint-copy h2 {
    margin-top: 12px;
    color: #f7f7fc;
    font-size: clamp(24px, 2.5vw, 31px);
    font-weight: 650;
    letter-spacing: -0.035em;
    line-height: 1.15;
  }

  .endpoint-desc {
    max-width: 560px;
    margin-top: 8px;
    color: #9fa6ba;
    font-size: 13.5px;
    line-height: 1.6;
  }

  .url-box {
    display: flex;
    align-items: center;
    gap: 10px;
    max-width: 700px;
    margin-top: 20px;
    padding: 7px 7px 7px 13px;
    background: rgba(5, 7, 12, 0.68);
    border: 1px solid rgba(255, 255, 255, 0.11);
    border-radius: 14px;
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.035),
      0 16px 34px -26px rgba(0, 0, 0, 0.9);
  }

  .url-icon {
    display: inline-flex;
    flex: 0 0 auto;
    color: #b2a6ff;
  }

  .mcp-url {
    flex: 1;
    min-width: 0;
    overflow-x: auto;
    color: #eceaff;
    font-family: var(--font-mono);
    font-size: 13.5px;
    font-weight: 500;
    line-height: 34px;
    white-space: nowrap;
    scrollbar-width: none;
  }

  .mcp-url::-webkit-scrollbar {
    display: none;
  }

  .url-box :global(.copy-btn) {
    height: 34px;
  }

  .endpoint-art {
    position: relative;
    flex: 0 0 auto;
    width: 154px;
    height: 154px;
    margin: 2px 10px 0 0;
  }

  .orbit {
    position: absolute;
    top: 50%;
    left: 50%;
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 50%;
    transform: translate(-50%, -50%);
  }

  .orbit-1 {
    width: 68px;
    height: 68px;
    border-color: rgba(139, 123, 247, 0.35);
    background: rgba(139, 123, 247, 0.05);
  }

  .orbit-2 {
    width: 108px;
    height: 108px;
    border-color: rgba(255, 255, 255, 0.085);
    border-style: dashed;
  }

  .orbit-3 {
    width: 148px;
    height: 148px;
    border-color: rgba(255, 255, 255, 0.06);
  }

  .orbit-core {
    position: absolute;
    top: 50%;
    left: 50%;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 46px;
    height: 46px;
    color: #ded9ff;
    background: linear-gradient(180deg, rgba(139, 123, 247, 0.34), rgba(139, 123, 247, 0.14));
    border: 1px solid rgba(176, 164, 255, 0.38);
    border-radius: 14px;
    box-shadow:
      0 14px 30px -14px rgba(124, 108, 240, 0.8),
      inset 0 1px 0 rgba(255, 255, 255, 0.16);
    transform: translate(-50%, -50%) rotate(-4deg);
  }

  .orbit-node {
    position: absolute;
    width: 7px;
    height: 7px;
    border-radius: 50%;
  }

  .node-1 {
    top: 22px;
    right: 35px;
    background: var(--emerald);
    box-shadow: 0 0 0 4px rgba(52, 211, 153, 0.12);
  }

  .node-2 {
    bottom: 32px;
    left: 18px;
    background: #a99bff;
    box-shadow: 0 0 0 4px rgba(139, 123, 247, 0.13);
  }

  .endpoint-stats {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 11px;
    margin-top: 25px;
  }

  .stat {
    min-width: 0;
    padding: 13px 15px 12px;
    background: rgba(255, 255, 255, 0.035);
    border: 1px solid rgba(255, 255, 255, 0.07);
    border-radius: 14px;
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.025);
  }

  .stat-label {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--muted);
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: 0.085em;
    line-height: 1.3;
    text-transform: uppercase;
  }

  .stat-label :global(svg) {
    color: #a99bff;
    opacity: 0.9;
  }

  .stat-value {
    margin-top: 7px;
    color: #f6f6fc;
    font-size: 26px;
    font-weight: 650;
    letter-spacing: -0.035em;
    line-height: 1.1;
  }

  .sync-line {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    min-height: 29px;
    margin-top: 7px;
  }

  .sync-dot {
    flex: 0 0 auto;
    width: 8px;
    height: 8px;
    border-radius: 50%;
  }

  .sync-dot.ok {
    background: var(--emerald);
    box-shadow: 0 0 0 4px rgba(52, 211, 153, 0.13);
  }

  .sync-dot.working {
    background: var(--amber);
    box-shadow: 0 0 0 4px rgba(251, 191, 36, 0.13);
  }

  .sync-dot.error {
    background: var(--rose);
    box-shadow: 0 0 0 4px rgba(251, 113, 133, 0.13);
  }

  .sync-value {
    min-width: 0;
    overflow-wrap: anywhere;
    color: #f6f6fc;
    font-size: 16px;
    font-weight: 630;
    letter-spacing: -0.015em;
    line-height: 1.25;
  }

  .stat-foot {
    margin-top: 4px;
    overflow: hidden;
    color: var(--faint);
    font-size: 11px;
    line-height: 1.4;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  @media (max-width: 900px) {
    .endpoint-art {
      width: 120px;
      height: 120px;
      margin-right: 0;
    }

    .orbit-3 {
      width: 116px;
      height: 116px;
    }

    .orbit-2 {
      width: 88px;
      height: 88px;
    }
  }

  @media (max-width: 760px) {
    .endpoint-card {
      padding: 22px;
    }

    .endpoint-art {
      display: none;
    }

    .endpoint-stats {
      gap: 8px;
      margin-top: 20px;
    }

    .stat {
      padding: 11px 12px;
    }

    .stat-label {
      font-size: 9.5px;
      letter-spacing: 0.06em;
    }

    .stat-value {
      font-size: 22px;
    }

    .sync-value {
      font-size: 14px;
    }

    .stat-foot {
      font-size: 10.25px;
    }
  }

  @media (max-width: 520px) {
    .endpoint-card {
      padding: 18px;
      border-radius: 20px;
    }

    .endpoint-copy h2 {
      font-size: 23px;
    }

    .endpoint-desc {
      font-size: 12.75px;
    }

    .url-box {
      gap: 7px;
      padding-left: 10px;
      margin-top: 16px;
    }

    .mcp-url {
      font-size: 12.25px;
    }

    .url-box :global(.copy-btn) {
      width: 34px;
      padding: 0;
      font-size: 0;
      gap: 0;
    }

    .endpoint-stats {
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }

    .stat {
      padding: 10px;
    }

    .stat-label :global(svg) {
      display: none;
    }

    .stat-label {
      font-size: 9px;
      letter-spacing: 0.05em;
    }

    .stat-value {
      font-size: 20px;
    }

    .sync-value {
      font-size: 12.5px;
    }

    .stat-foot {
      display: none;
    }

    .sync-line {
      min-height: 26px;
      margin-top: 7px;
    }
  }
</style>

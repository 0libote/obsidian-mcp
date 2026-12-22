<script lang="ts">
  import { onMount } from 'svelte';
  import CopyButton from './CopyButton.svelte';
  import Icon from './Icon.svelte';
  import Logo from './Logo.svelte';

  interface Props {
    busy: boolean;
    error: string;
    onUnlock: (secret: string) => Promise<void> | void;
  }

  let { busy, error, onUnlock }: Props = $props();
  let value = $state('');
  let showSecret = $state(false);
  let inputEl: HTMLInputElement | undefined = $state();

  onMount(() => {
    inputEl?.focus({ preventScroll: true });
  });

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const trimmed = value.trim();
    if (!trimmed || busy) return;
    await onUnlock(trimmed);
  }
</script>

<div class="lock-screen">
  <header class="lock-header">
    <Logo size={36} />
    <span class="header-note"><span class="header-dot"></span> Self-hosted server</span>
  </header>

  <main class="lock-main">
    <section class="hero" aria-labelledby="hero-title">
      <div class="hero-badge">
        <span class="hero-badge-dot"></span>
        Private by design
      </div>
      <h1 id="hero-title">Your vault.<br /><span class="hero-gradient">One secure endpoint.</span></h1>
      <p class="hero-copy">
        Connect AI clients to your Obsidian notes with folder-scoped access you control. Only grant access to clients you trust.
      </p>

      <div class="flow" aria-hidden="true">
        <div class="flow-node">
          <span class="flow-icon"><Icon name="folder" size={16} /></span>
          <span class="flow-label">Obsidian vault</span>
        </div>
        <div class="flow-link"><span></span><Icon name="arrow-right" size={13} /></div>
        <div class="flow-node flow-node-active">
          <span class="flow-icon"><Icon name="server" size={16} /></span>
          <span class="flow-label">MCP server</span>
        </div>
        <div class="flow-link"><span></span><Icon name="arrow-right" size={13} /></div>
        <div class="flow-node">
          <span class="flow-icon"><Icon name="sparkles" size={16} /></span>
          <span class="flow-label">AI clients</span>
        </div>
      </div>

      <ul class="features">
        <li>
          <span class="feature-icon"><Icon name="shield-check" size={17} /></span>
          <div>
            <strong>Owner controlled</strong>
            <span>Only you manage keys and access.</span>
          </div>
        </li>
        <li>
          <span class="feature-icon"><Icon name="folder" size={17} /></span>
          <div>
            <strong>Folder scoped</strong>
            <span>Grant only the notes a client needs.</span>
          </div>
        </li>
        <li>
          <span class="feature-icon"><Icon name="globe" size={17} /></span>
          <div>
            <strong>OAuth ready</strong>
            <span>Approve clients with clear consent.</span>
          </div>
        </li>
      </ul>
    </section>

    <section class="unlock-card card" aria-labelledby="unlock-title">
      <div class="card-glow" aria-hidden="true"></div>

      <div class="unlock-top">
        <div class="unlock-icon">
          <Icon name="lock" size={22} />
        </div>
        <span class="access-pill"><span class="live-dot"></span> Owner access</span>
      </div>

      <h2 id="unlock-title">Unlock your dashboard</h2>
      <p class="unlock-sub">Enter the owner secret to manage vault access, grants, and sync.</p>

      <form class="unlock-form" onsubmit={handleSubmit} novalidate>
        <div class="field">
          <label class="field-label" for="owner-secret">Owner secret</label>
          <div class="secret-input">
            <span class="leading-icon"><Icon name="key" size={17} /></span>
            <input
              id="owner-secret"
              name="owner-secret"
              type={showSecret ? 'text' : 'password'}
              bind:value
              bind:this={inputEl}
              placeholder="Paste your owner secret"
              autocomplete="current-password"
              autocapitalize="off"
              spellcheck="false"
              disabled={busy}
            />
            <button
              type="button"
              class="reveal-btn"
              onclick={() => (showSecret = !showSecret)}
              aria-label={showSecret ? 'Hide owner secret' : 'Show owner secret'}
              aria-pressed={showSecret}
              disabled={busy}
            >
              <Icon name={showSecret ? 'eye-off' : 'eye'} size={17} />
            </button>
          </div>
        </div>

        {#if error}
          <div class="alert alert-error" role="alert">
            <Icon name="alert-circle" size={16} />
            <span>{error}</span>
          </div>
        {/if}

        <button type="submit" class="btn btn-primary btn-lg btn-block unlock-btn" disabled={busy || !value.trim()}>
          {#if busy}
            <span class="spinner"></span>
            <span>Verifying access…</span>
          {:else}
            <span>Unlock dashboard</span>
            <Icon name="arrow-right" size={17} />
          {/if}
        </button>
      </form>

      <div class="help-divider"><span>Where do I find it?</span></div>

      <div class="helper-card">
        <div class="helper-head">
          <span class="helper-title"><span class="helper-icon"><Icon name="terminal" size={15} /></span> Run on your server</span>
          <CopyButton value="docker compose exec obsidian-mcp cat /data/owner" ariaLabel="Copy command" />
        </div>
        <div class="command">
          <code><span class="cmd-token">docker compose exec</span> obsidian-mcp <span class="cmd-token">cat</span> /data/owner</code>
        </div>
        <p>
          Run this in your Compose directory. This tab forgets the secret when you close it.
        </p>
      </div>
    </section>
  </main>

  <footer class="lock-footer">
    <span>Obsidian MCP</span>
    <span class="footer-sep"></span>
    <span>Self-hosted, single container</span>
  </footer>
</div>

<style>
  .lock-screen {
    position: relative;
    display: flex;
    flex-direction: column;
    min-height: 100dvh;
    overflow: hidden;
  }

  .lock-screen::before {
    content: '';
    position: absolute;
    top: -260px;
    left: -160px;
    width: 720px;
    height: 720px;
    border-radius: 50%;
    background: radial-gradient(circle, rgba(124, 108, 240, 0.18), transparent 66%);
    pointer-events: none;
  }

  .lock-screen::after {
    content: '';
    position: absolute;
    right: -220px;
    bottom: -280px;
    width: 660px;
    height: 660px;
    border-radius: 50%;
    background: radial-gradient(circle, rgba(16, 185, 129, 0.09), transparent 68%);
    pointer-events: none;
  }

  .lock-header {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    width: 100%;
    max-width: 1200px;
    margin: 0 auto;
    padding: 28px 40px 0;
  }

  .header-note {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    color: var(--muted);
    font-size: 12px;
    font-weight: 550;
    letter-spacing: 0.01em;
  }

  .header-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--emerald);
    box-shadow: 0 0 0 4px rgba(52, 211, 153, 0.12);
  }

  .lock-main {
    position: relative;
    z-index: 1;
    display: grid;
    grid-template-columns: minmax(0, 1.08fr) minmax(390px, 0.86fr);
    align-items: center;
    gap: clamp(44px, 6vw, 96px);
    flex: 1;
    width: 100%;
    max-width: 1180px;
    margin: 0 auto;
    padding: 36px 40px 56px;
  }

  .hero {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    padding-bottom: 10px;
  }

  .hero-badge {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 29px;
    padding: 0 12px;
    margin-bottom: 24px;
    color: var(--text-soft);
    background: rgba(255, 255, 255, 0.045);
    border: 1px solid var(--border);
    border-radius: 999px;
    font-size: 11.5px;
    font-weight: 600;
    letter-spacing: 0.02em;
  }

  .hero-badge-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--emerald);
    box-shadow: 0 0 0 3px rgba(52, 211, 153, 0.13);
  }

  .hero h1 {
    margin: 0;
    color: #f5f6fb;
    font-size: clamp(40px, 4.7vw, 62px);
    font-weight: 660;
    letter-spacing: -0.048em;
    line-height: 1.02;
  }

  .hero-gradient {
    background: linear-gradient(102deg, #f3f1ff 0%, #c3b7ff 46%, #8ee9c4 104%);
    -webkit-background-clip: text;
    background-clip: text;
    color: transparent;
  }

  .hero-copy {
    max-width: 500px;
    margin-top: 22px;
    color: var(--muted);
    font-size: 16px;
    line-height: 1.68;
    letter-spacing: -0.005em;
  }

  .flow {
    display: flex;
    align-items: center;
    gap: 10px;
    max-width: 100%;
    margin-top: 32px;
    padding: 10px;
    background: rgba(12, 14, 23, 0.62);
    border: 1px solid var(--border);
    border-radius: 16px;
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.035);
  }

  .flow-node {
    display: flex;
    align-items: center;
    gap: 9px;
    flex: 0 0 auto;
    height: 40px;
    padding: 0 11px 0 8px;
    border: 1px solid var(--border);
    border-radius: 11px;
    background: rgba(255, 255, 255, 0.03);
    color: var(--text-soft);
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
  }

  .flow-node-active {
    color: var(--text);
    background: linear-gradient(180deg, rgba(139, 123, 247, 0.19), rgba(139, 123, 247, 0.09));
    border-color: rgba(139, 123, 247, 0.38);
    box-shadow: 0 8px 24px -14px rgba(139, 123, 247, 0.7);
  }

  .flow-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    border-radius: 8px;
    background: rgba(255, 255, 255, 0.055);
    color: var(--muted);
  }

  .flow-node-active .flow-icon {
    color: #c9c0ff;
    background: rgba(139, 123, 247, 0.22);
  }

  .flow-link {
    display: flex;
    align-items: center;
    gap: 2px;
    flex: 1 1 28px;
    min-width: 24px;
    color: var(--faint);
  }

  .flow-link span {
    flex: 1;
    height: 1px;
    background: repeating-linear-gradient(90deg, rgba(255, 255, 255, 0.16) 0 4px, transparent 4px 8px);
  }

  .features {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 12px;
    width: 100%;
    max-width: 560px;
    margin-top: 24px;
  }

  .features li {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 13px;
    background: rgba(255, 255, 255, 0.022);
    border: 1px solid rgba(255, 255, 255, 0.06);
    border-radius: 13px;
  }

  .feature-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 30px;
    height: 30px;
    border-radius: 9px;
    color: var(--accent-bright);
    background: var(--accent-soft);
  }

  .features li:nth-child(2) .feature-icon {
    color: var(--emerald-bright);
    background: var(--emerald-soft);
  }

  .features li:nth-child(3) .feature-icon {
    color: #93c5fd;
    background: rgba(96, 165, 250, 0.11);
  }

  .features strong {
    display: block;
    margin-bottom: 3px;
    color: var(--text-soft);
    font-size: 12.5px;
    font-weight: 630;
    letter-spacing: -0.01em;
  }

  .features span:not(.feature-icon) {
    display: block;
    color: var(--faint);
    font-size: 11.5px;
    line-height: 1.45;
  }

  .unlock-card {
    width: 100%;
    max-width: 452px;
    justify-self: end;
    padding: 30px;
    overflow: hidden;
    border-radius: 24px;
    background: linear-gradient(180deg, rgba(23, 25, 40, 0.94) 0%, rgba(13, 16, 26, 0.97) 100%);
    border-color: rgba(255, 255, 255, 0.09);
  }

  .card-glow {
    position: absolute;
    top: -150px;
    right: -120px;
    width: 330px;
    height: 330px;
    border-radius: 50%;
    background: radial-gradient(circle, rgba(139, 123, 247, 0.2), transparent 68%);
    pointer-events: none;
  }

  .unlock-top {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    margin-bottom: 22px;
  }

  .unlock-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 48px;
    height: 48px;
    border: 1px solid rgba(139, 123, 247, 0.32);
    border-radius: 14px;
    color: #d2ccff;
    background: linear-gradient(180deg, rgba(139, 123, 247, 0.25), rgba(139, 123, 247, 0.1));
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.12),
      0 12px 26px -14px rgba(124, 108, 240, 0.7);
  }

  .access-pill {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 26px;
    padding: 0 10px;
    color: #a7f3d0;
    background: rgba(52, 211, 153, 0.08);
    border: 1px solid rgba(52, 211, 153, 0.2);
    border-radius: 999px;
    font-size: 11px;
    font-weight: 650;
    letter-spacing: 0.02em;
  }

  .live-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--emerald);
    box-shadow: 0 0 0 3px rgba(52, 211, 153, 0.14);
  }

  .unlock-card h2 {
    position: relative;
    color: var(--text);
    font-size: 24px;
    font-weight: 650;
    letter-spacing: -0.03em;
    line-height: 1.2;
  }

  .unlock-sub {
    position: relative;
    margin-top: 8px;
    color: var(--muted);
    font-size: 13.5px;
    line-height: 1.58;
  }

  .unlock-form {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 16px;
    margin-top: 24px;
  }

  .unlock-btn {
    margin-top: 2px;
    height: 48px;
  }

  .help-divider {
    position: relative;
    display: flex;
    align-items: center;
    gap: 12px;
    margin: 24px 0 16px;
    color: var(--faint);
    font-size: 10.5px;
    font-weight: 650;
    letter-spacing: 0.11em;
    text-transform: uppercase;
  }

  .help-divider::before,
  .help-divider::after {
    content: '';
    flex: 1;
    height: 1px;
    background: var(--border);
  }

  .helper-card {
    position: relative;
    padding: 14px;
    background: rgba(6, 8, 13, 0.52);
    border: 1px solid var(--border);
    border-radius: 14px;
  }

  .helper-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .helper-title {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    color: var(--text-soft);
    font-size: 12px;
    font-weight: 600;
  }

  .helper-icon {
    display: inline-flex;
    color: var(--accent-bright);
  }

  .helper-head :global(.copy-btn) {
    width: 30px;
    height: 30px;
    border-radius: 8px;
  }

  .command {
    margin-top: 10px;
    padding: 9px 11px;
    overflow-x: auto;
    background: rgba(0, 0, 0, 0.32);
    border: 1px solid rgba(255, 255, 255, 0.055);
    border-radius: 9px;
  }

  .command code {
    color: #d6d9e6;
    font-size: 11.5px;
    white-space: nowrap;
  }

  .cmd-token {
    color: var(--emerald-bright);
  }

  .helper-card p {
    margin-top: 10px;
    color: var(--faint);
    font-size: 11.5px;
    line-height: 1.55;
  }

  .lock-footer {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding: 0 24px 22px;
    color: var(--faint);
    font-size: 11.5px;
  }

  .footer-sep {
    width: 3px;
    height: 3px;
    border-radius: 50%;
    background: var(--faint);
    opacity: 0.65;
  }

  @media (max-width: 1080px) {
    .lock-main {
      gap: 48px;
      padding-left: 32px;
      padding-right: 32px;
    }

    .lock-header {
      padding-left: 32px;
      padding-right: 32px;
    }

    .features {
      grid-template-columns: 1fr;
      max-width: 360px;
    }

    .features li {
      flex-direction: row;
      align-items: center;
      gap: 12px;
    }

    .feature-icon {
      flex: 0 0 auto;
    }
  }

  @media (max-width: 880px) {
    .lock-header {
      padding: 22px 22px 0;
    }

    .lock-main {
      display: flex;
      flex-direction: column;
      justify-content: center;
      align-items: center;
      gap: 0;
      padding: 28px 20px 36px;
    }

    .hero {
      display: none;
    }

    .unlock-card {
      max-width: 448px;
      justify-self: auto;
      padding: 26px;
    }

    .lock-footer {
      padding-bottom: 20px;
    }
  }

  @media (max-width: 480px) {
    .lock-header {
      padding: 18px 16px 0;
    }

    .header-note {
      display: none;
    }

    .lock-main {
      padding: 22px 14px 28px;
      justify-content: flex-start;
    }

    .unlock-card {
      padding: 22px 18px;
      border-radius: 20px;
    }

    .unlock-card h2 {
      font-size: 22px;
    }

    .unlock-top {
      margin-bottom: 18px;
    }

    .unlock-icon {
      width: 44px;
      height: 44px;
    }

    .command code {
      font-size: 10.25px;
      line-height: 1.65;
      white-space: pre-wrap;
      overflow-wrap: anywhere;
    }

    .lock-footer {
      flex-wrap: wrap;
      row-gap: 4px;
      padding-bottom: 16px;
      font-size: 11px;
    }
  }
</style>

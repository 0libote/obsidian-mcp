<script lang="ts">
  import { onMount } from 'svelte';
  import { errorMessage, isAuthError, reindexVault, type CreatedGrant, type Status } from '../api';
  import ActivityPanel from './ActivityPanel.svelte';
  import EndpointCard from './EndpointCard.svelte';
  import GrantCreate from './GrantCreate.svelte';
  import GrantList from './GrantList.svelte';
  import Icon from './Icon.svelte';
  import Logo from './Logo.svelte';
  import SetupPanel from './SetupPanel.svelte';

  interface Props {
    status: Status;
    onRefresh: () => Promise<void>;
    onLock: () => void;
    onExpired: () => void;
  }

  let { status, onRefresh, onLock, onExpired }: Props = $props();

  let refreshing = $state(false);
  let reindexing = $state(false);
  let refreshError = $state('');
  let notice = $state<{ tone: 'success' | 'error'; text: string } | null>(null);
  let activeSection = $state('overview');
  let createdGrant = $state<CreatedGrant | null>(null);

  onMount(() => {
    if (typeof IntersectionObserver === 'undefined') return;

    const sections = Array.from(document.querySelectorAll<HTMLElement>('[data-section]'));
    if (sections.length === 0) return;

    const observer = new IntersectionObserver(
      (entries) => {
        const visible = entries
          .filter((entry) => entry.isIntersecting)
          .sort((a, b) => b.intersectionRatio - a.intersectionRatio);
        if (visible[0]) {
          const id = visible[0].target.getAttribute('data-section');
          if (id) activeSection = id;
        }
      },
      { rootMargin: '-18% 0px -62% 0px', threshold: [0, 0.2, 0.5, 1] },
    );

    sections.forEach((section) => observer.observe(section));
    return () => observer.disconnect();
  });

  async function handleRefresh() {
    if (refreshing) return;
    refreshing = true;
    refreshError = '';
    try {
      await onRefresh();
    } catch (err) {
      if (isAuthError(err)) {
        onExpired();
        return;
      }
      refreshError = errorMessage(err);
    } finally {
      refreshing = false;
    }
  }

  async function handleReindex() {
    if (reindexing) return;
    reindexing = true;
    notice = null;
    refreshError = '';

    try {
      await reindexVault();
      notice = { tone: 'success', text: 'Reindex requested. The vault index will refresh shortly.' };
      try {
        await onRefresh();
      } catch (err) {
        if (isAuthError(err)) {
          onExpired();
          return;
        }
      }
    } catch (err) {
      if (isAuthError(err)) {
        onExpired();
        return;
      }
      notice = { tone: 'error', text: errorMessage(err) };
    } finally {
      reindexing = false;
    }
  }

  function selectSection(id: string) {
    activeSection = id;
  }
</script>

<div class="dashboard">
  <aside class="sidebar">
    <div class="side-brand">
      <a class="brand-link" href="#overview" aria-label="Obsidian MCP dashboard" onclick={() => selectSection('overview')}>
        <Logo size={34} />
      </a>
    </div>

    <nav class="side-nav" aria-label="Dashboard sections">
      <p class="nav-label">Workspace</p>
      <a
        class="nav-link {activeSection === 'overview' ? 'active' : ''}"
        href="#overview"
        aria-current={activeSection === 'overview' ? 'true' : undefined}
        onclick={() => selectSection('overview')}
      >
        <span class="nav-icon"><Icon name="globe" size={17} /></span>
        <span>Overview</span>
      </a>
      <a
        class="nav-link {activeSection === 'access' ? 'active' : ''}"
        href="#access"
        aria-current={activeSection === 'access' ? 'true' : undefined}
        onclick={() => selectSection('access')}
      >
        <span class="nav-icon"><Icon name="key" size={17} /></span>
        <span>Access</span>
      </a>
      <a
        class="nav-link {activeSection === 'setup' ? 'active' : ''}"
        href="#setup"
        aria-current={activeSection === 'setup' ? 'true' : undefined}
        onclick={() => selectSection('setup')}
      >
        <span class="nav-icon"><Icon name="server" size={17} /></span>
        <span>Setup</span>
        <span class="nav-tag">Optional</span>
      </a>

      <p class="nav-label nav-label-spaced">Monitor</p>
      <a
        class="nav-link {activeSection === 'activity' ? 'active' : ''}"
        href="#activity"
        aria-current={activeSection === 'activity' ? 'true' : undefined}
        onclick={() => selectSection('activity')}
      >
        <span class="nav-icon"><Icon name="activity" size={17} /></span>
        <span>Activity</span>
        <span class="nav-count">{status.events.length}</span>
      </a>
    </nav>

    <div class="side-bottom">
      <div class="session-card">
        <span class="session-icon"><Icon name="shield-check" size={17} /></span>
        <div class="session-text">
          <strong>Owner session</strong>
          <span>Secret kept in this tab</span>
        </div>
        <span class="session-dot" aria-hidden="true"></span>
      </div>
      <button type="button" class="btn btn-ghost btn-block side-lock" onclick={onLock}>
        <Icon name="log-out" size={16} />
        <span>Lock dashboard</span>
      </button>
    </div>
  </aside>

  <div class="dash-main">
    <header class="topbar">
      <div class="topbar-left">
        <div class="mobile-brand">
          <Logo size={30} />
        </div>
        <div class="topbar-title">
          <div class="topbar-kicker"><span class="kicker-dot"></span> Connected</div>
          <h1>Control room</h1>
        </div>
      </div>

      <div class="topbar-actions">
        <button
          type="button"
          class="btn btn-secondary btn-sm reindex-btn"
          onclick={handleReindex}
          disabled={reindexing}
          aria-label="Reindex vault"
          title="Rebuild the note index"
        >
          {#if reindexing}
            <span class="spinner"></span>
            <span class="action-label">Reindexing…</span>
          {:else}
            <Icon name="refresh" size={15} />
            <span class="action-label">Reindex</span>
          {/if}
        </button>
        <button
          type="button"
          class="btn btn-secondary btn-sm btn-icon"
          onclick={handleRefresh}
          disabled={refreshing}
          aria-label="Refresh status"
          title="Refresh status"
        >
          <Icon name="refresh" size={16} class={refreshing ? 'spinning' : ''} />
        </button>
        <button
          type="button"
          class="btn btn-secondary btn-sm mobile-lock"
          onclick={onLock}
          aria-label="Lock dashboard"
        >
          <Icon name="log-out" size={15} />
          <span>Lock</span>
        </button>
      </div>
    </header>

    <nav class="mobile-nav" aria-label="Dashboard sections">
      <a
        href="#overview"
        class={activeSection === 'overview' ? 'active' : ''}
        onclick={() => selectSection('overview')}
      >
        Overview
      </a>
      <a
        href="#access"
        class={activeSection === 'access' ? 'active' : ''}
        onclick={() => selectSection('access')}
      >
        Access
      </a>
      <a
        href="#setup"
        class={activeSection === 'setup' ? 'active' : ''}
        onclick={() => selectSection('setup')}
      >
        Setup <span class="mobile-tag">Optional</span>
      </a>
      <a
        href="#activity"
        class={activeSection === 'activity' ? 'active' : ''}
        onclick={() => selectSection('activity')}
      >
        Activity <span class="mobile-count">{status.events.length}</span>
      </a>
    </nav>

    <main class="dash-content">
      {#if refreshError || notice}
        <div class="page-alerts">
          {#if refreshError}
            <div class="alert alert-error" role="alert">
              <Icon name="alert-circle" size={16} />
              <span class="alert-text">{refreshError}</span>
              <button
                type="button"
                class="alert-close"
                aria-label="Dismiss refresh error"
                onclick={() => (refreshError = '')}
              >
                <Icon name="x" size={14} />
              </button>
            </div>
          {/if}
          {#if notice}
            <div
              class="alert {notice.tone === 'success' ? 'alert-success' : 'alert-error'}"
              role={notice.tone === 'error' ? 'alert' : 'status'}
            >
              <Icon name={notice.tone === 'success' ? 'check-circle' : 'alert-circle'} size={16} />
              <span class="alert-text">{notice.text}</span>
              <button
                type="button"
                class="alert-close"
                aria-label="Dismiss notification"
                onclick={() => (notice = null)}
              >
                <Icon name="x" size={14} />
              </button>
            </div>
          {/if}
        </div>
      {/if}

      <section id="overview" data-section="overview" class="section-block overview-section" aria-label="Overview">
        <EndpointCard {status} />
      </section>

      <section id="access" data-section="access" class="section-block" aria-labelledby="access-heading">
        <div class="section-heading">
          <div>
            <p class="eyebrow">Access control</p>
            <h2 id="access-heading">Scoped grants</h2>
            <p class="section-sub">Create keys with folder-level permissions, then revoke them any time.</p>
          </div>
          <span class="section-pill">
            <Icon name="key" size={13} />
            {status.grants.length} active
          </span>
        </div>

        <div class="access-grid">
          <GrantCreate
            {createdGrant}
            onCreated={(grant) => (createdGrant = grant)}
            onDismiss={() => (createdGrant = null)}
            {onRefresh}
            {onExpired}
          />
          <GrantList
            grants={status.grants}
            {onRefresh}
            {onExpired}
            onRevoked={() => (createdGrant = null)}
          />
        </div>
      </section>

      <section id="setup" data-section="setup" class="section-block" aria-labelledby="setup-heading">
        <div class="section-heading">
          <div>
            <p class="eyebrow">Connection</p>
            <h2 id="setup-heading">Vault setup</h2>
            <p class="section-sub">Optional. Connect an Obsidian vault only when you need to.</p>
          </div>
        </div>
        <SetupPanel {onRefresh} {onExpired} />
      </section>

      <section id="activity" data-section="activity" class="section-block" aria-label="Activity">
        <ActivityPanel events={status.events} />
      </section>

      <footer class="dash-footer">
        <span>Obsidian MCP</span>
        <span class="footer-dot" aria-hidden="true"></span>
        <span>Session ends when this tab closes</span>
      </footer>
    </main>
  </div>
</div>

<style>
  .dashboard {
    position: relative;
    display: flex;
    align-items: flex-start;
    min-height: 100vh;
  }

  /* Sidebar */

  .sidebar {
    position: sticky;
    top: 0;
    z-index: 30;
    display: flex;
    flex-direction: column;
    flex: 0 0 252px;
    width: 252px;
    height: 100vh;
    padding: 22px 14px 14px;
    background: linear-gradient(180deg, rgba(11, 13, 22, 0.92) 0%, rgba(8, 10, 16, 0.86) 100%);
    border-right: 1px solid var(--border);
    backdrop-filter: blur(22px);
    -webkit-backdrop-filter: blur(22px);
  }

  .side-brand {
    display: flex;
    align-items: center;
    padding: 2px 10px 24px;
  }

  .brand-link {
    display: inline-flex;
    align-items: center;
    border-radius: 11px;
  }

  .side-nav {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 4px;
    padding: 0 4px;
    overflow-y: auto;
  }

  .nav-label {
    margin: 4px 0 6px;
    padding: 0 10px;
    color: var(--faint);
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.13em;
    line-height: 1.4;
    text-transform: uppercase;
  }

  .nav-label-spaced {
    margin-top: 22px;
  }

  .nav-link {
    position: relative;
    display: flex;
    align-items: center;
    gap: 10px;
    height: 40px;
    padding: 0 10px;
    color: var(--muted);
    border-radius: 11px;
    font-size: 13px;
    font-weight: 560;
    letter-spacing: -0.005em;
    transition:
      color 150ms ease,
      background-color 150ms ease,
      box-shadow 150ms ease;
  }

  .nav-link:hover {
    color: var(--text-soft);
    background: rgba(255, 255, 255, 0.04);
  }

  .nav-link:focus-visible {
    outline: 2px solid var(--accent-bright);
    outline-offset: 2px;
  }

  .nav-link.active {
    color: var(--text);
    background: linear-gradient(90deg, rgba(139, 123, 247, 0.17), rgba(139, 123, 247, 0.055));
    box-shadow: inset 0 0 0 1px rgba(139, 123, 247, 0.19);
  }

  .nav-link.active::before {
    content: '';
    position: absolute;
    top: 10px;
    bottom: 10px;
    left: -4px;
    width: 3px;
    border-radius: 0 3px 3px 0;
    background: var(--accent-bright);
    box-shadow: 0 0 12px rgba(139, 123, 247, 0.8);
  }

  .nav-icon {
    display: inline-flex;
    flex: 0 0 auto;
    opacity: 0.85;
  }

  .nav-link.active .nav-icon {
    color: var(--accent-bright);
    opacity: 1;
  }

  .nav-tag {
    display: inline-flex;
    align-items: center;
    height: 18px;
    margin-left: auto;
    padding: 0 6px;
    color: #fcd34d;
    background: rgba(251, 191, 36, 0.075);
    border: 1px solid rgba(251, 191, 36, 0.16);
    border-radius: 5px;
    font-size: 8.5px;
    font-weight: 700;
    letter-spacing: 0.05em;
    line-height: 1;
    text-transform: uppercase;
  }

  .nav-count {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 20px;
    height: 19px;
    margin-left: auto;
    padding: 0 5px;
    color: var(--muted);
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid var(--border);
    border-radius: 6px;
    font-family: var(--font-mono);
    font-size: 10px;
    font-weight: 600;
    line-height: 1;
  }

  .side-bottom {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 12px;
    padding: 12px 4px 0;
    border-top: 1px solid var(--border);
  }

  .session-card {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 10px;
    background: rgba(255, 255, 255, 0.028);
    border: 1px solid var(--border);
    border-radius: 12px;
  }

  .session-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: 0 0 auto;
    width: 30px;
    height: 30px;
    color: var(--emerald-bright);
    background: var(--emerald-soft);
    border: 1px solid rgba(52, 211, 153, 0.18);
    border-radius: 9px;
  }

  .session-text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .session-text strong {
    color: var(--text-soft);
    font-size: 11.5px;
    font-weight: 630;
    line-height: 1.35;
  }

  .session-text span {
    color: var(--faint);
    font-size: 10px;
    line-height: 1.35;
  }

  .session-dot {
    flex: 0 0 auto;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--emerald);
    box-shadow: 0 0 0 3px rgba(52, 211, 153, 0.12);
  }

  .side-lock {
    justify-content: flex-start;
    height: 36px;
    padding: 0 10px;
    font-size: 12.5px;
  }

  /* Main column */

  .dash-main {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .topbar {
    position: sticky;
    top: 0;
    z-index: 20;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    height: 74px;
    padding: 0 32px;
    background: rgba(8, 10, 16, 0.72);
    border-bottom: 1px solid var(--border);
    backdrop-filter: blur(20px);
    -webkit-backdrop-filter: blur(20px);
  }

  .topbar-left {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }

  .mobile-brand {
    display: none;
    align-items: center;
  }

  .topbar-kicker {
    display: flex;
    align-items: center;
    gap: 7px;
    color: var(--muted);
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.035em;
    line-height: 1.4;
  }

  .kicker-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--emerald);
    box-shadow: 0 0 0 3px rgba(52, 211, 153, 0.12);
  }

  .topbar h1 {
    margin-top: 1px;
    color: var(--text);
    font-size: 19px;
    font-weight: 650;
    letter-spacing: -0.028em;
    line-height: 1.25;
  }

  .topbar-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 0 0 auto;
  }

  .topbar-actions .spinner {
    width: 14px;
    height: 14px;
  }

  .mobile-lock {
    display: none;
  }

  .mobile-nav {
    display: none;
  }

  .dash-content {
    width: 100%;
    max-width: 1160px;
    margin: 0 auto;
    padding: 26px 32px 36px;
  }

  .page-alerts {
    display: flex;
    flex-direction: column;
    gap: 9px;
    margin-bottom: 18px;
  }

  .page-alerts .alert {
    align-items: center;
  }

  .alert-text {
    flex: 1;
    min-width: 0;
  }

  .alert-close {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: 0 0 auto;
    width: 24px;
    height: 24px;
    margin: -2px -4px -2px 4px;
    padding: 0;
    color: currentColor;
    background: transparent;
    border: 0;
    border-radius: 7px;
    opacity: 0.7;
    transition:
      opacity 150ms ease,
      background-color 150ms ease;
  }

  .alert-close:hover {
    background: rgba(255, 255, 255, 0.08);
    opacity: 1;
  }

  .section-block {
    margin-bottom: 32px;
    scroll-margin-top: 92px;
  }

  .overview-section {
    margin-bottom: 34px;
  }

  .section-heading {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 16px;
    margin-bottom: 15px;
    padding: 0 2px;
  }

  .section-heading h2 {
    margin-top: 5px;
    color: var(--text);
    font-size: 23px;
    font-weight: 650;
    letter-spacing: -0.03em;
    line-height: 1.2;
  }

  .section-sub {
    max-width: 580px;
    margin-top: 5px;
    color: var(--muted);
    font-size: 13px;
    line-height: 1.55;
  }

  .section-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: 0 0 auto;
    height: 28px;
    padding: 0 10px;
    margin-bottom: 2px;
    color: var(--text-soft);
    background: rgba(255, 255, 255, 0.035);
    border: 1px solid var(--border);
    border-radius: 9px;
    font-size: 11.5px;
    font-weight: 600;
    white-space: nowrap;
  }

  .section-pill :global(svg) {
    color: var(--accent-bright);
  }

  .access-grid {
    display: grid;
    grid-template-columns: minmax(360px, 0.86fr) minmax(0, 1.14fr);
    align-items: start;
    gap: 18px;
  }

  .dash-footer {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 8px 0 0;
    color: var(--faint);
    font-size: 11.5px;
  }

  .footer-dot {
    width: 3px;
    height: 3px;
    border-radius: 50%;
    background: var(--faint);
    opacity: 0.7;
  }

  @media (max-width: 1120px) {
    .access-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  @media (max-width: 980px) {
    .sidebar {
      display: none;
    }

    .topbar {
      height: 62px;
      padding: 0 20px;
    }

    .mobile-brand {
      display: flex;
    }

    .topbar-title {
      display: none;
    }

    .mobile-lock {
      display: inline-flex;
    }

    .mobile-nav {
      position: sticky;
      top: 62px;
      z-index: 19;
      display: flex;
      gap: 6px;
      padding: 9px 20px;
      overflow-x: auto;
      background: rgba(8, 10, 16, 0.84);
      border-bottom: 1px solid var(--border);
      backdrop-filter: blur(18px);
      -webkit-backdrop-filter: blur(18px);
      scrollbar-width: none;
    }

    .mobile-nav::-webkit-scrollbar {
      display: none;
    }

    .mobile-nav a {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      flex: 0 0 auto;
      height: 32px;
      padding: 0 11px;
      color: var(--muted);
      border: 1px solid transparent;
      border-radius: 9px;
      font-size: 12px;
      font-weight: 600;
      white-space: nowrap;
      transition:
        color 150ms ease,
        background-color 150ms ease,
        border-color 150ms ease;
    }

    .mobile-nav a:hover {
      color: var(--text-soft);
      background: rgba(255, 255, 255, 0.04);
    }

    .mobile-nav a.active {
      color: var(--text);
      background: var(--accent-soft);
      border-color: rgba(139, 123, 247, 0.24);
    }

    .mobile-tag {
      display: inline-flex;
      align-items: center;
      height: 16px;
      padding: 0 5px;
      color: #fcd34d;
      background: rgba(251, 191, 36, 0.08);
      border-radius: 4px;
      font-size: 8px;
      font-weight: 700;
      letter-spacing: 0.04em;
      text-transform: uppercase;
    }

    .mobile-count {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      min-width: 17px;
      height: 17px;
      padding: 0 4px;
      color: var(--text-soft);
      background: rgba(255, 255, 255, 0.07);
      border-radius: 5px;
      font-family: var(--font-mono);
      font-size: 9.5px;
      line-height: 1;
    }

    .dash-content {
      padding: 20px 20px 32px;
    }

    .section-block {
      margin-bottom: 26px;
      scroll-margin-top: 130px;
    }

    .overview-section {
      margin-bottom: 28px;
    }
  }

  @media (max-width: 620px) {
    .dash-content {
      padding: 16px 16px 28px;
    }

    .topbar {
      padding: 0 16px;
    }

    .mobile-nav {
      padding-left: 16px;
      padding-right: 16px;
    }

    .section-heading {
      align-items: flex-start;
      flex-direction: column;
      gap: 8px;
      margin-bottom: 12px;
    }

    .section-heading h2 {
      font-size: 21px;
    }

    .section-sub {
      font-size: 12.5px;
    }

    .section-pill {
      margin-bottom: 0;
    }

    .mobile-lock {
      width: 36px;
      padding: 0;
      gap: 0;
      font-size: 0;
    }

    .dash-footer {
      font-size: 11px;
    }
  }

  @media (max-width: 440px) {
    .topbar {
      padding: 0 12px;
    }

    .mobile-brand :global(.logo-word) {
      display: none;
    }

    .mobile-nav {
      padding-left: 12px;
      padding-right: 12px;
    }

    .dash-content {
      padding-left: 12px;
      padding-right: 12px;
    }

    .topbar-actions {
      gap: 6px;
    }
  }
</style>

<script lang="ts">
  import Icon from './Icon.svelte';

  interface Props {
    events: string[];
  }

  let { events }: Props = $props();
</script>

<section class="card activity-card" aria-labelledby="activity-title">
  <div class="activity-head">
    <div class="head-left">
      <span class="head-icon"><Icon name="activity" size={17} /></span>
      <div>
        <div class="head-title-line">
          <h3 id="activity-title">Activity</h3>
          <span class="count-pill">{events.length}</span>
        </div>
        <p>Recent sync and access events</p>
      </div>
    </div>
  </div>

  {#if events.length === 0}
    <div class="empty-state">
      <div class="empty-icon">
        <Icon name="activity" size={22} />
      </div>
      <p class="empty-title">No activity yet</p>
      <p class="empty-copy">Sync runs and client requests will appear here as they happen.</p>
    </div>
  {:else}
    <div class="timeline-wrap">
      <ol class="timeline">
        {#each events as event, index (index)}
          <li class="event">
            <span class="marker" aria-hidden="true"><span class="marker-dot"></span></span>
            <span class="event-index">{String(index + 1).padStart(2, '0')}</span>
            <p>{event}</p>
          </li>
        {/each}
      </ol>
    </div>
  {/if}
</section>

<style>
  .activity-card {
    overflow: hidden;
  }

  .activity-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 19px 20px 17px;
    border-bottom: 1px solid var(--border);
  }

  .head-left {
    display: flex;
    align-items: center;
    gap: 11px;
    min-width: 0;
  }

  .head-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: 0 0 auto;
    width: 36px;
    height: 36px;
    color: #8de8c4;
    background: rgba(52, 211, 153, 0.08);
    border: 1px solid rgba(52, 211, 153, 0.2);
    border-radius: 11px;
  }

  .head-title-line {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .activity-head h3 {
    color: var(--text);
    font-size: 14.5px;
    font-weight: 650;
    letter-spacing: -0.015em;
  }

  .head-left p {
    margin-top: 2px;
    color: var(--muted);
    font-size: 12px;
    line-height: 1.4;
  }

  .count-pill {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 22px;
    height: 21px;
    padding: 0 6px;
    color: var(--text-soft);
    background: rgba(255, 255, 255, 0.06);
    border: 1px solid var(--border);
    border-radius: 7px;
    font-family: var(--font-mono);
    font-size: 10.5px;
    font-weight: 600;
  }

  .timeline-wrap {
    max-height: 376px;
    overflow-y: auto;
    padding: 6px 0;
  }

  .timeline {
    display: flex;
    flex-direction: column;
    position: relative;
  }

  .event {
    position: relative;
    display: grid;
    grid-template-columns: 16px 26px minmax(0, 1fr);
    align-items: start;
    gap: 8px;
    padding: 11px 20px;
    transition: background-color 150ms ease;
  }

  .event:hover {
    background: rgba(255, 255, 255, 0.018);
  }

  .event + .event::before {
    content: '';
    position: absolute;
    top: -8px;
    left: 27.5px;
    width: 1px;
    height: 16px;
    background: var(--border);
  }

  .marker {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 20px;
  }

  .marker-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: #9e91ff;
    box-shadow: 0 0 0 4px rgba(139, 123, 247, 0.12);
  }

  .event:first-child .marker-dot {
    background: var(--emerald);
    box-shadow: 0 0 0 4px rgba(52, 211, 153, 0.12);
  }

  .event-index {
    padding-top: 2px;
    color: var(--faint);
    font-family: var(--font-mono);
    font-size: 9.75px;
    font-weight: 550;
    letter-spacing: 0.03em;
  }

  .event p {
    color: var(--text-soft);
    font-size: 12.75px;
    line-height: 1.55;
    overflow-wrap: anywhere;
  }

  .event:first-child p {
    color: var(--text);
  }

  .empty-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    padding: 46px 24px 52px;
    text-align: center;
  }

  .empty-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 54px;
    height: 54px;
    margin-bottom: 15px;
    color: var(--emerald-bright);
    background: radial-gradient(circle at 35% 25%, rgba(52, 211, 153, 0.2), rgba(52, 211, 153, 0.05));
    border: 1px solid rgba(52, 211, 153, 0.22);
    border-radius: 17px;
  }

  .empty-title {
    color: var(--text-soft);
    font-size: 13.5px;
    font-weight: 630;
  }

  .empty-copy {
    max-width: 290px;
    margin-top: 5px;
    color: var(--faint);
    font-size: 12.25px;
    line-height: 1.55;
  }

  @media (max-width: 520px) {
    .activity-head {
      padding: 16px;
    }

    .event {
      padding: 11px 16px;
    }
  }
</style>

<script lang="ts">
  import { connectVault, errorMessage, isAuthError, loginObsidian } from '../api';
  import CopyButton from './CopyButton.svelte';
  import Logo from './Logo.svelte';

  interface Props {
    claimed: boolean;
    verified: boolean;

    error: string;
    onUnlock: (username: string, password: string, key?: string) => Promise<void>;
    onRefresh: () => Promise<void>;
    onExpired: () => void;
    onLock: () => void;
  }

  let { claimed, verified, error, onUnlock, onRefresh, onExpired, onLock }: Props = $props();
  let username = $state('');
  let localPassword = $state('');
  let confirm = $state('');
  let key = $state('');
  let email = $state('');
  let password = $state('');
  let mfa = $state('');
  let vaults = $state<string[]>([]);
  let vault = $state('');
  let encryption = $state('');
  let write = $state(false);
  let pending = $state(false);
  let issue = $state('');
  let connected = $state(false);
  const step = $derived(!verified ? 1 : vaults.length ? 3 : 2);
  const command = 'docker compose exec obsidian-mcp cat /data/owner';

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (pending) return;
    pending = true;
    issue = '';
    try {
      if (!verified) {
        if (!claimed && localPassword !== confirm) {
          issue = 'The passwords do not match.';
          return;
        }
        await onUnlock(username, localPassword, claimed ? undefined : key.trim());
        localPassword = confirm = '';
        key = '';
      } else if (!vaults.length) {
        const result = await loginObsidian({email: email.trim(), password, mfa: mfa.trim()});
        password = mfa = '';
        vaults = result.vaults;
        vault = vaults[0] ?? '';
        if (!vault) issue = 'No synced vaults found. Check your Obsidian Sync subscription.';
      } else {
        if (!connected) {
          await connectVault({vault, password: encryption, write});
          connected = true;
          encryption = '';
        }
        await onRefresh();
      }
    } catch (err) {
      if (verified && isAuthError(err)) {
        onExpired();
        vaults = [];
        encryption = password = mfa = '';
      } else issue = errorMessage(err);
    } finally {
      pending = false;
    }
  }

  function back() {
    issue = '';
    encryption = password = mfa = '';
    write = false;
    if (vaults.length) vaults = [];
    else onLock();
  }
</script>

<main>
  <section>
    <Logo size={30} />
    <h1>{verified ? 'Connect Obsidian Sync' : claimed ? 'Sign in' : 'Create your WebUI account'}</h1>
    {#if !claimed || verified}
      <ol aria-label="Setup progress">
        {#each ['Owner', 'Obsidian Sync', 'Vault'] as label, i}
          <li aria-current={step === i+1 ? 'step' : undefined} class={step >= i+1 ? 'active' : ''}>
            {i+1}. {label}
          </li>
        {/each}
      </ol>
    {/if}
    <form onsubmit={submit}>
      {#if !verified}
        {#if !claimed}
          <p>Use your setup key once. Choose a separate password for this dashboard.</p>
          <label>Setup key<input required type="password" autocomplete="off" bind:value={key} /></label>
          <details>
            <summary>Where do I find the setup key?</summary>
            <div class="command"><code>{command}</code><CopyButton value={command} ariaLabel="Copy command" /></div>
          </details>
        {/if}
        <label>Username<input required name="username" autocomplete="username" bind:value={username} /></label>
        <label>{claimed ? 'Password' : 'Password (at least 12 characters)'}<input required type="password" name="password" minlength={claimed ? 1 : 12} autocomplete={claimed ? 'current-password' : 'new-password'} bind:value={localPassword} /></label>
        {#if !claimed}
          <label>Confirm password<input required type="password" autocomplete="new-password" bind:value={confirm} /></label>
        {/if}
      {:else if !vaults.length}
        <p>Sign in to Obsidian to list your synced vaults.</p>
        <label>Email<input required type="email" autocomplete="username" bind:value={email} /></label>
        <label>Obsidian password<input required type="password" autocomplete="current-password" bind:value={password} /></label>
        <label>Two-factor code (if enabled)<input autocomplete="one-time-code" inputmode="numeric" bind:value={mfa} /></label>
      {:else if connected}
        <p>Vault connected. Open the dashboard to manage client access.</p>
      {:else}
        <label>Vault<select bind:value={vault}>{#each vaults as name}<option value={name}>{name}</option>{/each}</select></label>
        <label>Encryption password (if required)<input type="password" autocomplete="off" bind:value={encryption} /></label>
        <label class="write"><input type="checkbox" bind:checked={write} /> Enable two-way sync</label>
        <p>{write ? 'Clients with write permissions can change your synced notes.' : 'Read-only. Changes from Obsidian will download to this server.'}</p>
      {/if}
      {#if issue || error}<p role="alert">{issue || error}</p>{/if}
      <div class="actions">
        {#if verified && !connected}<button type="button" disabled={pending} onclick={back}>{vaults.length ? 'Back' : 'Sign out'}</button>{/if}
        <button type="submit" disabled={pending}>
          {pending ? 'Please wait…' : step === 1 ? (claimed ? 'Sign in' : 'Create account') : step === 2 ? 'Sign in to Obsidian' : connected ? 'Open dashboard' : 'Connect vault'}
        </button>
      </div>
    </form>
  </section>
</main>

<style>
  main { min-height:100dvh; display:grid; place-items:center; padding:32px 22px; background:#101113; }
  section { width:min(100%, 430px); min-width:0; }
  h1 { margin:32px 0 24px; font-size:26px; font-weight:600; letter-spacing:-.035em; }
  ol { display:flex; gap:8px; margin:0 0 26px; padding:0; list-style:none; }
  li { flex:1; padding-bottom:10px; border-bottom:2px solid #343538; color:#999ba2; font-size:13px; white-space:nowrap; }
  li.active { color:#d1c6ff; border-color:#aa94ff; }
  form,label { display:grid; gap:18px; min-width:0; }
  label { gap:8px; font-size:14px; font-weight:550; }
  p,summary { color:#b6b7be; font-size:14px; line-height:1.55; }
  summary { cursor:pointer; }
  details .command { margin-top:12px; }
  .command { display:flex; align-items:center; gap:8px; padding:10px 12px; background:#202124; border-radius:7px; }
  code { flex:1; font:12px/1.6 var(--font-mono); overflow-wrap:anywhere; }
  input,select,button { padding:0 12px; height:44px; border:1px solid #43454a; border-radius:7px; background:#191a1d; color:inherit; font:inherit; min-width:0; }
  input:focus,select:focus { outline:2px solid #af9cff; outline-offset:1px; }
  .write,.actions { display:flex; align-items:center; gap:10px; }
  input[type=checkbox] { height:17px; width:17px; accent-color:#aa94ff; }
  button { cursor:pointer; font-size:14px; font-weight:600; }
  button[type=submit] { flex:1; background:#b6a4ff; border:0; color:#171129; }
  button:hover { filter:brightness(1.08); }
  button:disabled { opacity:.65; cursor:wait; }
  [role=alert] { color:#ffa3ab; }
</style>

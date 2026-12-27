<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import { approveOAuth, errorMessage, isAuthError } from '../api';
  import { DEFAULT_PERMISSIONS, PERMISSIONS, type Permission } from '../permissions';
  import CopyButton from './CopyButton.svelte';
  import Logo from './Logo.svelte';

  let { onExpired }: { onExpired: () => void } = $props();

  const query = window.location.search;
  const params = new URLSearchParams(query);
  const clientId = params.get('client_id') ?? '';
  const redirectUri = params.get('redirect_uri') ?? '';
  const destination = URL.canParse(redirectUri) ? new URL(redirectUri) : null;
  const loopback = destination && ['127.0.0.1', '[::1]', 'localhost'].includes(destination.hostname);

  let name = $state('');
  let folder = $state('/');
  let permissions = $state<Permission[]>([...DEFAULT_PERMISSIONS]);
  let remote = $state(false);
  let busy = $state(false);
  let error = $state('');
  let callback = $state<string | null>(null);
  let expires: ReturnType<typeof setTimeout> | undefined;
  let heading = $state<HTMLHeadingElement>();
  onDestroy(() => clearTimeout(expires));

  async function handleApprove(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    error = '';
    if (!folder.trim()) {
      error = 'Enter a folder or use / for the entire vault.';
      return;
    }
    if (!permissions.length) {
      error = 'Select at least one permission.';
      return;
    }

    busy = true;
    try {
      const { redirect } = await approveOAuth({ query, name: name.trim(), folder: folder.trim(), permissions: [...permissions] });
      if (!remote) {
        window.location.assign(redirect);
        return;
      }
      callback = redirect;
      expires = setTimeout(() => {
        callback = '';
      }, 120_000);
      await tick();
      heading?.focus();
    } catch (err) {
      busy = false;
      if (isAuthError(err)) onExpired();
      else error = errorMessage(err);
    }
  }
</script>

<svelte:head><title>Vault access · Obsidian MCP</title></svelte:head>

<main>
  <Logo size={24} />
  {#if !clientId || !destination}
    <h1>Incomplete sign-in link</h1>
    <p role="alert">Return to the app and start sign-in again.</p>
  {:else if callback !== null}
    <h1 tabindex="-1" bind:this={heading}>Finish in your terminal</h1>
    {#if callback}
      <p>Paste this link at the callback URL prompt in the terminal that started sign-in. It expires in two minutes. Keep it private.</p>
      <CopyButton value={callback} label="Copy callback URL" />
      <details>
        <summary>Copy manually</summary>
        <input aria-label="Callback URL" readonly value={callback} onfocus={(event) => event.currentTarget.select()} />
      </details>
    {:else}
      <p role="alert">The link expired. Start sign-in again in your terminal.</p>
    {/if}
  {:else}
    <h1>Allow access to your vault?</h1>
    <p>Return address</p>
    <code dir="ltr">{redirectUri}</code>
    <details>
      <summary>Client ID</summary>
      <code>{clientId}</code>
    </details>

    <form method="post" onsubmit={handleApprove}>
      {#if loopback}
        <fieldset disabled={busy}>
          <legend>Where did you start sign-in?</legend>
          <div class="choices">
            <label><input type="radio" name="location" bind:group={remote} value={false} />This computer</label>
            <label><input type="radio" name="location" bind:group={remote} value={true} />Remote terminal</label>
          </div>
          {#if remote}
            <p>After approval, paste the link into your terminal’s callback prompt. For Codex, start with <code>codex mcp login &lt;name&gt; --no-browser</code>.</p>
          {/if}
        </fieldset>
      {/if}

      <div>
        <label for="connection-name">Connection name <span>(optional)</span></label>
        <input id="connection-name" name="name" bind:value={name} maxlength="100"
          placeholder={destination.origin} autocomplete="off" disabled={busy} />
      </div>

      <div>
        <label for="folder">Folder</label>
        <input id="folder" name="folder" bind:value={folder} aria-describedby="hint" required
          autocomplete="off" autocapitalize="none" spellcheck="false" disabled={busy} />
        <p id="hint">Use / for the entire vault or enter a path like Projects/Work.</p>
      </div>

      <fieldset disabled={busy}>
        <legend>Permissions</legend>
        {#each PERMISSIONS as permission}
          <label>
            <input type="checkbox" name="permissions" value={permission.id} bind:group={permissions} />
            {permission.description}
          </label>
        {/each}
      </fieldset>

      {#if error}<p role="alert">{error}</p>{/if}
      <footer>
        <button type="button" onclick={() => window.location.replace('/')} disabled={busy}>Deny</button>
        <button type="submit" disabled={busy}>{busy ? 'Approving…' : remote ? 'Allow and get link' : 'Allow access'}</button>
      </footer>
    </form>
  {/if}
</main>

<style>
  main { max-width: 33rem; margin: auto; padding: clamp(24px, 6vh, 72px) 20px 32px; }
  h1 { font-size: 1.55rem; letter-spacing: -.035em; margin: 24px 0 12px; line-height: 1.25; }
  p, summary { color: var(--muted); font-size: .84rem; }
  p { margin: 5px 0; }
  code { font-size: .84rem; overflow-wrap: anywhere; unicode-bidi: isolate; }
  details { margin-top: 6px; }
  summary { cursor: pointer; width: fit-content; padding-block: 3px; }
  summary:hover { color: var(--text); }
  form { display: grid; gap: 19px; margin-top: 18px; border-top: 1px solid var(--border-strong); padding-top: 18px; }
  fieldset { padding: 0; margin: 0; border: 0; min-width: 0; }
  legend, label[for] { font-weight: 600; padding: 0; margin-bottom: 5px; }
  label span { color: var(--muted); font-weight: 400; }
  label { display: flex; align-items: center; gap: 10px; cursor: pointer; }
  fieldset label { min-height: 33px; color: var(--text-soft); font-size: .875rem; }
  .choices, footer { display: flex; flex-wrap: wrap; column-gap: 24px; }
  input { margin: 0; }
  input:is([type=checkbox], [type=radio]) { accent-color: var(--accent-bright); width: 16px; height: 16px; flex: none; cursor: pointer; }
  input:not([type]) { width: 100%; border: 1px solid var(--border-bright); background: var(--surface); border-radius: 6px; padding: 8px 10px; font: 1rem var(--font-mono); }
  footer { border-top: 1px solid var(--border-strong); padding-top: 18px; justify-content: flex-end; gap: 10px; }
  button { background: var(--surface-2); border: 0; padding: 9px 18px; border-radius: 6px; font-weight: 550; }
  button[type=submit] { background: var(--accent-bright); color: var(--bg); }
  button:hover { filter: brightness(1.12); }
  button:disabled { opacity: .65; }
  [role=alert] { color: var(--rose); }
  main > p { margin-bottom: 10px; }
  @media (pointer: coarse) {
    fieldset label, button { min-height: 48px; }
  }
</style>

<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { createGrant, editGrant, errorMessage, isAuthError, type Grant } from '../api';
  import { DEFAULT_PERMISSIONS, PERMISSIONS } from '../permissions';
  import CopyButton from './CopyButton.svelte';

  interface Props {
    grant?: Grant;
    onDismiss: () => void;
    onRefresh: () => Promise<void>;
    onExpired: () => void;
  }

  let { grant, onDismiss, onRefresh, onExpired }: Props = $props();
  let dialog: HTMLDialogElement;
  const initial = untrack(() => grant);
  let name = $state(initial?.name ?? '');
  let folder = $state(initial?.folder || '/');
  let permissions = $state([...(initial?.permissions ?? DEFAULT_PERMISSIONS)]);
  let key = $state('');
  let error = $state('');
  let busy = $state(false);

  onMount(() => dialog.showModal());

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy || key) return;
    busy = true;
    try {
      const input = { name: name.trim(), folder: folder.trim(), permissions };
      if (grant) await editGrant({ id: grant.id, ...input });
      else key = (await createGrant(input)).key;
      await onRefresh();
      if (grant) dialog.close();
    } catch (err) {
      if (isAuthError(err)) onExpired();
      else error = errorMessage(err);
    } finally {
      busy = false;
    }
  }
</script>

<dialog bind:this={dialog} aria-labelledby="title" oncancel={e => { if (busy) e.preventDefault(); }} onclose={onDismiss}>
  {#if key}
    <h2 id="title">API key for {name}</h2>
    <p>Copy this key now. You won’t be able to view it again.</p>
    <code>{key}</code>
    <footer><CopyButton value={key} label="Copy key" /><button class="primary" onclick={() => dialog.close()}>Done</button></footer>
  {:else}
    <form onsubmit={submit}>
      <h2 id="title">{grant ? 'Edit client access' : 'New API key'}</h2>
      {#if grant?.kind === 'OAuth'}
        <p>OAuth client · {name}</p>
      {:else}
        <label>Name<input required maxlength="100" bind:value={name} /></label>
      {/if}
      <label>Folder<input required bind:value={folder} aria-describedby="scope" /></label>
      <p id="scope">Use / for the whole vault or a path such as Projects/Work.</p>
      <fieldset>
        <legend>Permissions</legend>
        {#each PERMISSIONS as permission}
          <label><input type="checkbox" bind:group={permissions} value={permission.id} />{permission.label}</label>
        {/each}
      </fieldset>
      {#if error}<p role="alert">{error}</p>{/if}
      <footer>
        <button type="button" disabled={busy} onclick={() => dialog.close()}>Cancel</button>
        <button class="primary" disabled={busy || !permissions.length || !name.trim() || !folder.trim()}>{grant ? (busy ? 'Saving…' : 'Save changes') : (busy ? 'Creating…' : 'Create key')}</button>
      </footer>
    </form>
  {/if}
</dialog>

<style>
  dialog { width: min(430px, 92vw); margin: auto; padding: 24px; color: #eee; background: #191a1d; border: 1px solid #414248; border-radius: 10px; overflow-wrap: anywhere; }
  dialog::backdrop { background: #0009; }
  h2 { font-size: 18px; font-weight: 600; margin-bottom: 16px; }
  label, legend { font-size: 14px; font-weight: 500; }
  form > label { display: grid; gap: 6px; margin-top: 16px; }
  input, button, code { background: #101113; border: 1px solid #43454a; border-radius: 6px; padding: 9px 11px; min-width: 0; }
  p { font-size: 13px; color: #b9bbc3; margin-top: 6px; }
  fieldset { margin: 20px 0; padding: 0; border: 0; display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
  legend { margin-bottom: 10px; }
  fieldset label { display: flex; align-items: center; gap: 8px; cursor: pointer; }
  input[type=checkbox] { margin: 0; width: 16px; height: 16px; accent-color: #b6a4ff; }
  code { display: block; margin-top: 12px; font-size: 13px; user-select: all; }
  footer { display: flex; gap: 10px; justify-content: flex-end; margin-top: 24px; }
  button { background: #25262a; font-size: 14px; }
  button:disabled { opacity: .55; }
  .primary { background: #b6a4ff; color: #18142c; border-color: transparent; font-weight: 600; }
  [role=alert] { color: #ffadad; }
</style>

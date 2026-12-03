<script lang="ts">
  // The launcher's two dialogs, both forms the player works through: Microsoft sign-in and Send logs. Messages go
  // through notifications (lib/notify.svelte.ts) instead.
  import Copy from "@lucide/svelte/icons/copy";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import { onDestroy } from "svelte";
  import { api, listen, message } from "../lib/api";
  import { app } from "../lib/state.svelte";
  import { notify } from "../lib/notify.svelte";
  import Modal from "./Modal.svelte";

  const close = () => (app.dialog = null);

  // ---- Microsoft sign-in ----
  let code = $state("");
  let codeUrl = $state("");
  let signStatus = $state("Contacting Microsoft");
  let signError = $state("");
  let copied = $state(false);
  let signing = false;
  const unlisten: (() => void)[] = [];

  listen<{ code: string; url: string }>("ms-code", (c) => {
    code = c.code;
    codeUrl = c.url;
    signStatus = "Waiting for you to enter the code";
  }).then((u) => unlisten.push(u));
  listen<string>("ms-status", (t) => (signStatus = t)).then((u) => unlisten.push(u));
  onDestroy(() => unlisten.forEach((u) => u()));

  async function startSignIn() {
    if (signing) return;
    signing = true;
    code = "";
    signError = "";
    signStatus = "Contacting Microsoft";
    try {
      app.accounts = await api.microsoftSignIn();
      if (app.dialog?.kind === "signin") close();
      notify({ kind: "success", title: `Signed in as ${app.selected?.name ?? "your account"}`, detail: "Microsoft account, ready to play." });
    } catch (e) {
      signError = message(e);
    } finally {
      signing = false;
    }
  }

  function cancelSignIn() {
    api.cancelMicrosoftSignIn();
    close();
  }

  async function copyCode() {
    try {
      await navigator.clipboard.writeText(code);
      copied = true;
      setTimeout(() => (copied = false), 1500);
    } catch {
      /* the code is on screen to type */
    }
  }

  $effect(() => {
    if (app.dialog?.kind === "signin") startSignIn();
  });

  // ---- Send logs ----
  let parts = $state<[string, string][]>([]);
  let chosen = $state<string[]>([]);
  let note = $state("");
  let size = $state("");
  let sending = $state(false);
  let reportId = $state("");
  let sendError = $state("");

  $effect(() => {
    if (app.dialog?.kind === "logs" && parts.length === 0) {
      api.logParts().then((p) => {
        parts = p;
        chosen = p.map(([k]) => k);
      });
    }
  });
  $effect(() => {
    if (app.dialog?.kind !== "logs" || chosen.length === 0) return;
    const pick = [...chosen];
    api
      .previewLogs(pick)
      .then((b) => (size = `${b.files.length} files, ${b.bytes < 1024 * 1024 ? `${Math.max(1, Math.round(b.bytes / 1024))} KB` : `${(b.bytes / 1048576).toFixed(1)} MB`}`))
      .catch((e) => (size = message(e)));
  });

  async function sendLogs() {
    sending = true;
    sendError = "";
    try {
      reportId = await api.sendLogs(note, chosen, !!app.dialog?.crash);
    } catch (e) {
      sendError = message(e);
    } finally {
      sending = false;
    }
  }

  function closeLogs() {
    reportId = "";
    note = "";
    sendError = "";
    close();
  }

  function toggle(k: string) {
    chosen = chosen.includes(k) ? chosen.filter((x) => x !== k) : [...chosen, k];
  }
</script>

{#if app.dialog?.kind === "signin"}
  <Modal title="Sign in with Microsoft" onclose={cancelSignIn} locked width={420}>
    {#if signError}
      <p class="err">{signError}</p>
    {:else if code}
      <p>Your browser opened microsoft.com/link. Enter this code there and sign in:</p>
      <div class="code">
        <span>{code}</span>
        <button class="btn" onclick={copyCode}><Copy size={14} strokeWidth={1.75} />{copied ? "Copied" : "Copy"}</button>
      </div>
      <p class="status"><span class="spinner"></span>{signStatus}</p>
    {:else}
      <p class="status"><span class="spinner"></span>{signStatus}</p>
    {/if}
    {#snippet actions()}
      {#if code && !signError}
        <button class="btn ghost" onclick={() => api.openLink(codeUrl)}><ExternalLink size={14} strokeWidth={1.75} />Open the page again</button>
      {/if}
      {#if signError}
        <button class="btn" onclick={startSignIn}>Try again</button>
      {/if}
      <button class="btn" onclick={cancelSignIn}>Cancel</button>
    {/snippet}
  </Modal>
{:else if app.dialog?.kind === "logs"}
  <Modal title={reportId ? "Logs sent" : "Send logs to luka's team"} onclose={closeLogs} locked={sending} width={480}>
    {#if reportId}
      <p>Thank you. Quote this report id when you talk to luka's team:</p>
      <div class="code"><span>{reportId}</span></div>
    {:else}
      <p>Sign-in secrets, your Windows user name, e-mail and IP addresses, and game chat are taken out before anything is sent.</p>
      <div class="parts">
        {#each parts as [k, label] (k)}
          <label class="check">
            <input type="checkbox" checked={chosen.includes(k)} onchange={() => toggle(k)} />
            <span class="box" aria-hidden="true"></span>
            <span>{label}</span>
          </label>
        {/each}
      </div>
      <textarea class="field area" bind:value={note} placeholder="What went wrong? (optional)" maxlength="1000"></textarea>
      <p class="size faint">{size}</p>
      {#if sendError}<p class="err">{sendError}</p>{/if}
    {/if}
    {#snippet actions()}
      {#if reportId}
        <button class="btn primary" onclick={closeLogs}>Done</button>
      {:else}
        <button class="btn ghost" onclick={closeLogs} disabled={sending}>Cancel</button>
        <button class="btn primary" onclick={sendLogs} disabled={sending || chosen.length === 0}>{sending ? "Sending" : "Send"}</button>
      {/if}
    {/snippet}
  </Modal>
{/if}

<style>
  p + p {
    margin-top: var(--s2);
  }
  .err {
    color: var(--danger);
  }
  .code {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s3);
    margin: var(--s3) 0;
    padding: 12px var(--s3);
    border-radius: var(--radius);
    background: var(--bg-sunken);
    border: 1px solid var(--border);
  }
  .code span {
    font-family: var(--mono);
    font-size: 20px;
    font-weight: 600;
    letter-spacing: 0.12em;
    color: var(--text);
    user-select: all;
  }
  .status {
    display: flex;
    align-items: center;
    gap: var(--s2);
    font-size: 12px;
  }
  .spinner {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 2px solid var(--border-strong);
    border-top-color: var(--lavender);
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .parts {
    display: flex;
    flex-direction: column;
    gap: var(--s1);
    margin: var(--s3) 0;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 4px 0;
    color: var(--text);
    cursor: pointer;
  }
  .check input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
  .box {
    width: 16px;
    height: 16px;
    flex-shrink: 0;
    border-radius: 4px;
    border: 1px solid var(--border-strong);
    background: var(--bg-sunken);
    transition:
      background var(--fast) var(--ease),
      border-color var(--fast) var(--ease);
  }
  .check input:checked + .box {
    background: var(--accent);
    border-color: var(--accent);
    background-image: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16' fill='none' stroke='white' stroke-width='2.2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M4 8.5l2.5 2.5L12 5.5'/%3E%3C/svg%3E");
  }
  .check input:focus-visible + .box {
    outline: 2px solid var(--accent-line);
    outline-offset: 2px;
  }
  .area {
    height: 72px;
    padding: var(--s2) 10px;
    resize: none;
  }
  .size {
    margin-top: var(--s1);
    font-size: 12px;
  }
</style>

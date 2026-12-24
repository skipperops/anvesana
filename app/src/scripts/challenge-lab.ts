import { getChallenge } from '../content/challenges';
import { EngineClient } from '../lib/engine-client';
import { loadProgress, recordValidatedPass } from '../lib/persistence';
import { mountTerminal, printExecResponse, writeCommand } from '../lib/terminal-view';

const root = document.querySelector<HTMLElement>('#challenge-root');
if (root) {
  const challengeId = root.dataset.challengeId || '';
  const challenge = getChallenge(challengeId);
  if (!challenge) {
    throw new Error(`unknown challenge: ${challengeId}`);
  }

  const statusEl = document.querySelector<HTMLElement>('#engine-status')!;
  const termHost = document.querySelector<HTMLElement>('#challenge-terminal')!;
  const form = document.querySelector<HTMLFormElement>('#challenge-form')!;
  const input = document.querySelector<HTMLInputElement>('#challenge-input')!;
  const runButton = document.querySelector<HTMLButtonElement>('#run-command')!;
  const checkButton = document.querySelector<HTMLButtonElement>('#check-command')!;
  const stopButton = document.querySelector<HTMLButtonElement>('#stop-command')!;
  const resetButton = document.querySelector<HTMLButtonElement>('#reset-session')!;
  const resultEl = document.querySelector<HTMLElement>('#validation-result')!;
  const progressEl = document.querySelector<HTMLElement>('#challenge-progress')!;
  const workspace = document.querySelector<HTMLElement>('#lab-workspace');
  const divider = document.querySelector<HTMLElement>('#lab-divider');

  if (workspace && divider) {
    const MIN_BRIEF = 280;
    const MAX_BRIEF = 620;
    let dragging = false;
    const currentWidth = () =>
      Number(divider.getAttribute('aria-valuenow')) || workspace.getBoundingClientRect().left + 400;
    const setBriefWidth = (width: number) => {
      const clamped = Math.min(MAX_BRIEF, Math.max(MIN_BRIEF, width));
      workspace.style.setProperty('--brief-width', `${Math.round(clamped)}px`);
      divider.setAttribute('aria-valuenow', String(Math.round(clamped)));
    };
    divider.addEventListener('pointerdown', (event) => {
      dragging = true;
      divider.classList.add('dragging');
      divider.setPointerCapture?.(event.pointerId);
      document.body.style.userSelect = 'none';
      event.preventDefault();
    });
    window.addEventListener('pointermove', (event) => {
      if (!dragging) return;
      setBriefWidth(event.clientX - workspace.getBoundingClientRect().left);
    });
    const endDrag = () => {
      if (!dragging) return;
      dragging = false;
      divider.classList.remove('dragging');
      document.body.style.userSelect = '';
    };
    window.addEventListener('pointerup', endDrag);
    window.addEventListener('pointercancel', endDrag);
    divider.addEventListener('keydown', (event) => {
      if (event.key === 'ArrowLeft') {
        event.preventDefault();
        setBriefWidth(currentWidth() - 24);
      } else if (event.key === 'ArrowRight') {
        event.preventDefault();
        setBriefWidth(currentWidth() + 24);
      }
    });
  }

  const term = mountTerminal(termHost, 16);
  const client = new EngineClient();
  let busy = false;

  function setState(state: 'booting' | 'ready' | 'busy' | 'error', label: string): void {
    root!.dataset.engineState = state;
    statusEl.textContent = label;
  }

  function setBusy(value: boolean): void {
    busy = value;
    input.disabled = value;
    runButton.disabled = value;
    checkButton.disabled = value;
    resetButton.disabled = value;
    if (value) setState('busy', 'running…');
    else setState('ready', 'ready');
  }

  function renderProgress(): void {
    const progress = loadProgress(localStorage);
    const done = progress.challenges[challengeId]?.passed === true;
    progressEl.textContent = done ? 'Completed' : 'Not started';
    progressEl.classList.toggle('success', done);
  }

  function showResult(kind: 'success' | 'fail' | 'warning', message: string): void {
    resultEl.hidden = false;
    resultEl.className = `notice ${kind}`;
    resultEl.textContent = message;
    resultEl.dataset.status = kind === 'success' ? 'pass' : 'fail';
  }

  async function resetSession(): Promise<void> {
    await client.init({ mode: 'challenge', fixtures: challenge!.fixtures.visible });
    term.writeln('\x1b[33m[session reset]\x1b[0m');
  }

  form.addEventListener('submit', async (event) => {
    event.preventDefault();
    if (busy) return;
    const command = input.value.trim();
    if (!command) return;
    setBusy(true);
    try {
      writeCommand(term, command);
      const res = await client.exec(command);
      printExecResponse(term, res);
    } catch (error) {
      term.writeln('\x1b[31mERROR: ' + (error as Error).message + '\x1b[0m');
    } finally {
      setBusy(false);
      input.focus();
    }
  });

  checkButton.addEventListener('click', async () => {
    if (busy) return;
    const command = input.value.trim();
    if (!command) {
      showResult('warning', 'Enter a command before checking your answer.');
      return;
    }
    setBusy(true);
    term.writeln('\x1b[36m[check] ' + command + '\x1b[0m');
    try {
      const res = (await client.validate(
        challenge,
        command,
        challenge.fixtures.visible,
        challenge.fixtures.hidden,
      )) as Record<string, any>;
      if (res.status === 'pass') {
        recordValidatedPass(localStorage, challengeId, res);
        renderProgress();
        showResult('success', 'Passed! Your command matched both the visible and hidden fixtures.');
        term.writeln('\x1b[32m✓ challenge passed\x1b[0m');
      } else {
        const classification = res.classification || 'fail';
        const hints = Array.isArray(res.hints) ? res.hints.filter(Boolean).join(' ') : '';
        const detail = res.detail && typeof res.detail === 'object' ? res.detail : null;
        let message = `Not yet (${classification}). ${hints}`.trim();
        if (detail?.kind) message += ` Detail: ${detail.kind}.`;
        showResult('fail', message);
        term.writeln('\x1b[31m✗ not yet — ' + classification + '\x1b[0m');
      }
    } catch (error) {
      showResult('fail', 'Validation failed: ' + (error as Error).message);
    } finally {
      setBusy(false);
      input.focus();
    }
  });

  stopButton.addEventListener('click', async () => {
    try {
      await client.interrupt();
    } catch (error) {
      term.writeln('\x1b[31mERROR: ' + (error as Error).message + '\x1b[0m');
    }
  });

  resetButton.addEventListener('click', async () => {
    if (busy) return;
    setBusy(true);
    try {
      await resetSession();
    } catch (error) {
      term.writeln('\x1b[31mERROR: ' + (error as Error).message + '\x1b[0m');
      showResult('fail', 'Reset failed: ' + (error as Error).message);
    } finally {
      setBusy(false);
      input.focus();
    }
  });

  input.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') {
      input.value = '';
      resultEl.hidden = true;
    }
  });

  renderProgress();
  term.writeln('Anvesana challenge session');
  term.writeln('Files are mounted in /work. Enter a command and choose Run or Check answer.');
  setState('booting', 'Booting engine…');

  (async () => {
    try {
      const ready = await client.waitForReady();
      await client.init({ mode: 'challenge', fixtures: challenge.fixtures.visible });
      setState('ready', `ready (ABI ${ready.abi ?? '?'})`);
      term.writeln('\x1b[32mengine ready\x1b[0m');
      input.focus();
    } catch (error) {
      setState('error', 'engine failed to start');
      term.writeln('\x1b[31mFATAL: ' + (error as Error).message + '\x1b[0m');
      showResult('fail', 'Engine failed to start: ' + (error as Error).message);
    }
  })();
}

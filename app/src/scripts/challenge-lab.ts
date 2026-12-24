import { getChallenge } from '../content/challenges';
import { requireElement, startElapsedTicker } from '../lib/dom';
import { EngineSession } from '../lib/engine-session';
import { loadProgress, recordValidatedPass } from '../lib/persistence';
import {
  attachShell,
  mountTerminal,
  printExecEvent,
  printExecResponse,
  type ShellHandle,
} from '../lib/terminal-view';

const root = document.querySelector<HTMLElement>('#challenge-root');
if (root) {
  const challengeId = root.dataset.challengeId || '';
  const foundChallenge = getChallenge(challengeId);
  if (!foundChallenge) {
    throw new Error(`unknown challenge: ${challengeId}`);
  }
  const challenge = foundChallenge;

  const statusEl = requireElement<HTMLElement>('#engine-status', root);
  const termHost = requireElement<HTMLElement>('#challenge-terminal', root);
  const form = requireElement<HTMLFormElement>('#challenge-form', root);
  const input = requireElement<HTMLInputElement>('#challenge-input', root);
  const checkButton = requireElement<HTMLButtonElement>('#check-command', root);
  const stopButton = requireElement<HTMLButtonElement>('#stop-command', root);
  const resetButton = requireElement<HTMLButtonElement>('#reset-session', root);
  const resultEl = requireElement<HTMLElement>('#validation-result', root);
  const progressEl = requireElement<HTMLElement>('#challenge-progress', root);
  const workspace = root.querySelector<HTMLElement>('#lab-workspace');
  const divider = root.querySelector<HTMLElement>('#lab-divider');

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
  let busy = false;
  let shell: ShellHandle | null = null;
  let session: EngineSession | null = null;

  function setState(state: 'booting' | 'ready' | 'busy' | 'error', label: string): void {
    root!.dataset.engineState = state;
    statusEl.textContent = label;
  }

  function setBusy(value: boolean, label = 'running…'): void {
    busy = value;
    input.disabled = value;
    checkButton.disabled = value;
    resetButton.disabled = value;
    const healthy =
      !session || (session.currentState !== 'failed' && session.currentState !== 'terminated');
    shell?.setEnabled(!value && healthy);
    if (value) setState('busy', label);
    else if (healthy) setState('ready', 'ready');
    else setState('error', 'engine failed — reset to restart');
  }

  function renderProgress(): void {
    const progress = loadProgress(localStorage);
    const done = progress.challenges[challengeId]?.passed === true;
    progressEl.textContent = done ? 'Completed' : 'Not started';
    progressEl.classList.toggle('success', done);
  }

  function showResult(
    kind: 'success' | 'fail' | 'warning',
    message: string,
    status?: 'pass' | 'fail' | 'warning',
  ): void {
    resultEl.hidden = false;
    resultEl.className = `notice ${kind}`;
    resultEl.textContent = message;
    resultEl.dataset.status = status ?? (kind === 'success' ? 'pass' : kind === 'fail' ? 'fail' : 'warning');
  }

  async function runTerminalCommand(command: string): Promise<void> {
    if (busy || !session) return;
    input.value = command;
    setBusy(true, 'running…');
    let streamedEvents = false;
    const stopTicker = startElapsedTicker((seconds) => {
      if (busy) statusEl.textContent = `running… ${seconds.toFixed(1)}s`;
    }, 100);
    try {
      const res = await session.exec(command, {
        onEvent: (event) => {
          streamedEvents = true;
          printExecEvent(term, event);
        },
      });
      if (!streamedEvents) printExecResponse(term, res);
    } catch (error) {
      term.writeln('\x1b[31mERROR: ' + (error instanceof Error ? error.message : String(error)) + '\x1b[0m');
    } finally {
      stopTicker();
      setBusy(false);
    }
  }

  async function interruptRunningCommand(): Promise<void> {
    if (!session) return;
    try {
      await session.interrupt();
    } catch (error) {
      term.writeln('\x1b[31mERROR: ' + (error instanceof Error ? error.message : String(error)) + '\x1b[0m');
    }
  }

  shell = attachShell(term, termHost, {
    prompt: '$ ',
    onSubmit: runTerminalCommand,
    onInterrupt: interruptRunningCommand,
  });
  shell.setEnabled(false);

  session = new EngineSession({
    init: { mode: 'challenge', fixtures: challenge.fixtures.visible },
    onState: (state, error) => {
      if (state !== 'failed') return;
      const message = error?.message || 'unknown error';
      setState('error', 'engine failed — reset to restart');
      shell?.setEnabled(false);
      showResult('fail', `Engine failed: ${message}. Use Reset session to restart.`);
    },
  });

  async function resetSession(): Promise<void> {
    if (!session) throw new Error('engine session unavailable');
    const init = { mode: 'challenge' as const, fixtures: challenge.fixtures.visible };
    if (session.currentState === 'failed') {
      await session.restart(init);
    } else {
      await session.reinit(init);
    }
    input.value = '';
    resultEl.hidden = true;
    shell?.resetScreen([
      '\x1b[33m[session reset] — files remounted in /work.\x1b[0m',
      'Type a shell command in the terminal and press Enter.',
    ]);
  }

  async function checkAnswer(): Promise<void> {
    if (busy || !session) return;
    const command = input.value.trim();
    if (!command) {
      showResult('warning', 'Run a command in the terminal, or enter an answer command to check.');
      input.focus();
      return;
    }
    setBusy(true, 'checking…');
    try {
      const res = await session.validate(
        challenge,
        command,
        challenge.fixtures.visible,
        challenge.fixtures.hidden,
      );
      if (res.status === 'pass') {
        const saved = recordValidatedPass(localStorage, challengeId, res);
        if (saved) {
          renderProgress();
          showResult('success', 'Passed! Your command matched both the visible and hidden fixtures.');
        } else {
          showResult(
            'warning',
            'Passed! Your command matched both fixtures, but progress could not be saved to Local Storage.',
            'pass',
          );
        }
      } else {
        const classification = res.classification || 'fail';
        const hints = Array.isArray(res.hints) ? res.hints.filter(Boolean).join(' ') : '';
        const detail = res.detail && typeof res.detail === 'object' ? res.detail : null;
        let message = `Not yet (${classification}). ${hints}`.trim();
        if (detail?.kind) message += ` Detail: ${detail.kind}.`;
        showResult('fail', message);
      }
    } catch (error) {
      showResult('fail', 'Validation failed: ' + (error instanceof Error ? error.message : String(error)));
    } finally {
      setBusy(false);
      shell?.focus();
    }
  }

  form.addEventListener('submit', (event) => {
    event.preventDefault();
    void checkAnswer();
  });

  stopButton.addEventListener('click', () => {
    void interruptRunningCommand();
  });

  resetButton.addEventListener('click', async () => {
    if (busy) return;
    setBusy(true, 'resetting…');
    try {
      await resetSession();
    } catch (error) {
      term.writeln('\x1b[31mERROR: ' + (error instanceof Error ? error.message : String(error)) + '\x1b[0m');
      showResult('fail', 'Reset failed: ' + (error instanceof Error ? error.message : String(error)));
    } finally {
      setBusy(false);
      shell?.focus();
    }
  });

  input.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') {
      input.value = '';
      resultEl.hidden = true;
    }
  });

  window.addEventListener('pagehide', () => {
    shell?.dispose();
    session?.dispose();
  });

  renderProgress();
  term.writeln('Anvesana challenge session');
  term.writeln('Type a shell command in this terminal and press Enter.');
  term.writeln('Use the box below only to check your answer.');
  setState('booting', 'Booting engine…');

  (async () => {
    try {
      const ready = await session!.boot();
      term.writeln('\x1b[32mengine ready\x1b[0m');
      shell?.setEnabled(true);
      shell?.prompt();
      setState('ready', `ready (ABI ${ready.abi ?? '?'})`);
      shell?.focus();
    } catch (error) {
      setState('error', 'engine failed to start');
      term.writeln('\x1b[31mFATAL: ' + (error instanceof Error ? error.message : String(error)) + '\x1b[0m');
      showResult('fail', 'Engine failed to start: ' + (error instanceof Error ? error.message : String(error)));
    }
  })();
}

export function mountTerminal(host: HTMLElement, rows = 18): any {
  const TerminalCtor = (window as any).Terminal;
  if (typeof TerminalCtor !== 'function') {
    throw new Error('xterm.js did not load');
  }
  const term = new TerminalCtor({
    convertEol: true,
    fontSize: 13,
    cols: 100,
    rows,
    scrollback: 1000,
    theme: {
      background: '#100f0d',
      foreground: '#f0ebe0',
      cursor: '#e3a455',
      selectionBackground: '#4a3a26',
    },
  });
  term.open(host);
  return term;
}

export function writeCommand(term: any, cmdline: string): void {
  term.write('$ ' + cmdline + '\r\n');
}

export function printExecResponse(term: any, res: any): void {
  if (res.stdout) term.write(String(res.stdout).replace(/\n/g, '\r\n'));
  if (res.stderr) term.write('\x1b[31m' + String(res.stderr).replace(/\n/g, '\r\n') + '\x1b[0m');
  if (res.limitHit) term.writeln('[limit-hit]');
  if (typeof res.exitStatus === 'number' && res.exitStatus !== 0) {
    term.writeln('[exit ' + res.exitStatus + ']');
  }
}

/**
 * Lightweight Bash-style completeness check for terminal input.
 *
 * This is intentionally a lexical/structural check, not a full parser: it
 * decides whether pressing Enter should show a continuation prompt (`> `)
 * instead of submitting. Syntax errors that cannot be completed by adding
 * more lines (for example `if; fi`) are left for the engine to report.
 */

type PendingHeredoc = { delimiter: string; stripTabs: boolean };

function isWhitespace(ch: string): boolean {
  return ch === ' ' || ch === '\t';
}

function isHeredocDelimiterStop(ch: string): boolean {
  return (
    ch === ' ' ||
    ch === '\t' ||
    ch === '\n' ||
    ch === ';' ||
    ch === '|' ||
    ch === '&' ||
    ch === '<' ||
    ch === '>' ||
    ch === '(' ||
    ch === ')'
  );
}

/** Scan a single-quoted string starting at the opening quote. */
function scanSingle(src: string, start: number): number {
  const end = src.indexOf("'", start + 1);
  return end === -1 ? -1 : end + 1;
}

/** Scan a backtick command substitution starting at the opening backtick. */
function scanBacktick(src: string, start: number): number {
  let i = start + 1;
  while (i < src.length) {
    const ch = src[i];
    if (ch === '\\') {
      i += 2;
      continue;
    }
    if (ch === '`') return i + 1;
    i += 1;
  }
  return -1;
}

/** Scan a `$(...)` command substitution starting at `$`. */
function scanCommandSubstitution(src: string, start: number): number {
  let i = start + 2;
  let depth = 1;
  while (i < src.length) {
    const ch = src[i];
    if (ch === '\\') {
      i += 2;
      continue;
    }
    if (ch === "'") {
      const next = scanSingle(src, i);
      if (next === -1) return -1;
      i = next;
      continue;
    }
    if (ch === '"') {
      const next = scanDouble(src, i);
      if (next === -1) return -1;
      i = next;
      continue;
    }
    if (ch === '`') {
      const next = scanBacktick(src, i);
      if (next === -1) return -1;
      i = next;
      continue;
    }
    if (ch === '$' && src[i + 1] === '{') {
      const next = scanParameterExpansion(src, i);
      if (next === -1) return -1;
      i = next;
      continue;
    }
    if (ch === '$' && src[i + 1] === '(') {
      const next =
        src[i + 2] === '('
          ? scanArithmeticExpansion(src, i)
          : scanCommandSubstitution(src, i);
      if (next === -1) return -1;
      i = next;
      continue;
    }
    if (ch === '(') {
      depth += 1;
    } else if (ch === ')') {
      depth -= 1;
      if (depth === 0) return i + 1;
    }
    i += 1;
  }
  return -1;
}

/** Scan a `$((...))` arithmetic expansion starting at `$`. */
function scanArithmeticExpansion(src: string, start: number): number {
  let i = start + 3;
  let depth = 1;
  while (i < src.length) {
    const ch = src[i];
    if (ch === '\\') {
      i += 2;
      continue;
    }
    if (ch === "'") {
      const next = scanSingle(src, i);
      if (next === -1) return -1;
      i = next;
      continue;
    }
    if (ch === '"') {
      const next = scanDouble(src, i);
      if (next === -1) return -1;
      i = next;
      continue;
    }
    if (ch === '(') {
      depth += 1;
    } else if (ch === ')') {
      if (depth === 1 && src[i + 1] === ')') return i + 2;
      depth -= 1;
      if (depth < 0) return -1;
    }
    i += 1;
  }
  return -1;
}

/** Scan a top-level `((...))` arithmetic command starting at the first `(`. */
function scanArithmeticCommand(src: string, start: number): number {
  let i = start + 2;
  let depth = 1;
  while (i < src.length) {
    const ch = src[i];
    if (ch === '\\') {
      i += 2;
      continue;
    }
    if (ch === "'") {
      const next = scanSingle(src, i);
      if (next === -1) return -1;
      i = next;
      continue;
    }
    if (ch === '"') {
      const next = scanDouble(src, i);
      if (next === -1) return -1;
      i = next;
      continue;
    }
    if (ch === '(') {
      depth += 1;
    } else if (ch === ')') {
      if (depth === 1 && src[i + 1] === ')') return i + 2;
      depth -= 1;
    }
    i += 1;
  }
  return -1;
}

/** Scan a `${...}` parameter expansion starting at `$`. */
function scanParameterExpansion(src: string, start: number): number {
  let i = start + 2;
  let depth = 1;
  while (i < src.length) {
    const ch = src[i];
    if (ch === '\\') {
      i += 2;
      continue;
    }
    if (ch === "'") {
      const next = scanSingle(src, i);
      if (next === -1) return -1;
      i = next;
      continue;
    }
    if (ch === '"') {
      const next = scanDouble(src, i);
      if (next === -1) return -1;
      i = next;
      continue;
    }
    if (ch === '`') {
      const next = scanBacktick(src, i);
      if (next === -1) return -1;
      i = next;
      continue;
    }
    if (ch === '$' && src[i + 1] === '{') {
      depth += 1;
      i += 2;
      continue;
    }
    if (ch === '$' && src[i + 1] === '(') {
      const next =
        src[i + 2] === '('
          ? scanArithmeticExpansion(src, i)
          : scanCommandSubstitution(src, i);
      if (next === -1) return -1;
      i = next;
      continue;
    }
    if (ch === '{') {
      depth += 1;
    } else if (ch === '}') {
      depth -= 1;
      if (depth === 0) return i + 1;
    }
    i += 1;
  }
  return -1;
}

/** Scan a double-quoted string starting at the opening quote. */
function scanDouble(src: string, start: number): number {
  let i = start + 1;
  while (i < src.length) {
    const ch = src[i];
    if (ch === '\\') {
      i += 2;
      continue;
    }
    if (ch === '"') return i + 1;
    if (ch === '`') {
      const next = scanBacktick(src, i);
      if (next === -1) return -1;
      i = next;
      continue;
    }
    if (ch === '$' && src[i + 1] === '{') {
      const next = scanParameterExpansion(src, i);
      if (next === -1) return -1;
      i = next;
      continue;
    }
    if (ch === '$' && src[i + 1] === '(') {
      const next =
        src[i + 2] === '('
          ? scanArithmeticExpansion(src, i)
          : scanCommandSubstitution(src, i);
      if (next === -1) return -1;
      i = next;
      continue;
    }
    i += 1;
  }
  return -1;
}

/** Parse the delimiter word of a heredoc redirection starting after `<<`/`<<-`. */
function parseHeredocDelimiter(
  src: string,
  start: number,
): { delimiter: string; next: number } | null {
  let i = start;
  while (i < src.length && isWhitespace(src[i])) i += 1;
  if (i >= src.length || isHeredocDelimiterStop(src[i])) return null;
  let delimiter = '';
  let saw = false;
  while (i < src.length && !isHeredocDelimiterStop(src[i])) {
    const ch = src[i];
    if (ch === "'") {
      const end = src.indexOf("'", i + 1);
      if (end === -1) return null;
      delimiter += src.slice(i + 1, end);
      i = end + 1;
      saw = true;
      continue;
    }
    if (ch === '"') {
      let j = i + 1;
      let closed = false;
      while (j < src.length) {
        if (src[j] === '\\' && j + 1 < src.length) {
          delimiter += src[j + 1];
          j += 2;
          continue;
        }
        if (src[j] === '"') {
          closed = true;
          j += 1;
          break;
        }
        delimiter += src[j];
        j += 1;
      }
      if (!closed) return null;
      i = j;
      saw = true;
      continue;
    }
    if (ch === '\\') {
      if (i + 1 >= src.length) return null;
      delimiter += src[i + 1];
      i += 2;
      saw = true;
      continue;
    }
    delimiter += ch;
    i += 1;
    saw = true;
  }
  return saw ? { delimiter, next: i } : null;
}

function popBlock(stack: string[], kind: string): void {
  const index = stack.lastIndexOf(kind);
  if (index !== -1) stack.splice(index, 1);
}

/**
 * Return true when the input ends inside a quote, substitution, compound
 * command, heredoc, line continuation, or trailing pipeline/list operator.
 */
export function commandNeedsContinuation(source: string): boolean {
  const src = source.replace(/\r\n?/g, '\n');
  const len = src.length;
  const stack: string[] = [];
  const heredocs: PendingHeredoc[] = [];

  let i = 0;
  let word = '';
  let wordPlain = true;
  let inWord = false;
  let expectCommand = true;
  let lastOperator: string | null = null;

  function finalizeWord(): void {
    if (!inWord) return;
    const token = word;
    const plain = wordPlain;
    word = '';
    wordPlain = true;
    inWord = false;

    if (stack.length > 0 && stack[stack.length - 1] === 'doubleBracket') {
      if (plain && token === ']]') stack.pop();
      return;
    }

    if (plain && token === '[[') {
      stack.push('doubleBracket');
      lastOperator = null;
      return;
    }
    if (plain && token === ']]') {
      popBlock(stack, 'doubleBracket');
      lastOperator = null;
      return;
    }

    if (plain && expectCommand) {
      if (token === 'if') {
        stack.push('if');
        expectCommand = true;
        lastOperator = null;
        return;
      }
      if (token === 'for' || token === 'while' || token === 'until') {
        stack.push('loop');
        expectCommand = true;
        lastOperator = null;
        return;
      }
      if (token === 'case') {
        stack.push('case');
        expectCommand = true;
        lastOperator = null;
        return;
      }
      if (token === '{') {
        stack.push('brace');
        expectCommand = true;
        lastOperator = null;
        return;
      }
      if (token === 'fi') {
        popBlock(stack, 'if');
        expectCommand = true;
        lastOperator = null;
        return;
      }
      if (token === 'done') {
        popBlock(stack, 'loop');
        expectCommand = true;
        lastOperator = null;
        return;
      }
      if (token === 'esac') {
        popBlock(stack, 'case');
        expectCommand = true;
        lastOperator = null;
        return;
      }
      if (token === '}') {
        popBlock(stack, 'brace');
        expectCommand = true;
        lastOperator = null;
        return;
      }
      if (token === 'then' || token === 'do' || token === 'else' || token === 'elif') {
        expectCommand = true;
        lastOperator = null;
        return;
      }
    }

    expectCommand = false;
    lastOperator = null;
  }

  function consumeHeredocs(): boolean {
    if (heredocs.length === 0) return true;
    const pending = heredocs.splice(0, heredocs.length);
    for (const heredoc of pending) {
      let found = false;
      while (i <= len) {
        const lineEnd = src.indexOf('\n', i);
        const end = lineEnd === -1 ? len : lineEnd;
        const rawLine = src.slice(i, end);
        const line = heredoc.stripTabs ? rawLine.replace(/^\t+/, '') : rawLine;
        i = lineEnd === -1 ? len : lineEnd + 1;
        if (line === heredoc.delimiter) {
          found = true;
          break;
        }
        if (lineEnd === -1) break;
      }
      if (!found) return false;
    }
    return true;
  }

  while (i < len) {
    const ch = src[i];

    if (ch === ' ' || ch === '\t' || ch === '\r') {
      finalizeWord();
      i += 1;
      continue;
    }

    if (ch === '\\') {
      if (i + 1 >= len) return true;
      if (src[i + 1] === '\n') {
        i += 2;
        continue;
      }
      word += src[i + 1];
      wordPlain = false;
      inWord = true;
      i += 2;
      continue;
    }

    if (ch === "'") {
      const next = scanSingle(src, i);
      if (next === -1) return true;
      inWord = true;
      wordPlain = false;
      i = next;
      continue;
    }

    if (ch === '"') {
      const next = scanDouble(src, i);
      if (next === -1) return true;
      inWord = true;
      wordPlain = false;
      i = next;
      continue;
    }

    if (ch === '`') {
      const next = scanBacktick(src, i);
      if (next === -1) return true;
      inWord = true;
      wordPlain = false;
      i = next;
      continue;
    }

    if (ch === '$') {
      if (src[i + 1] === '(') {
        const next =
          src[i + 2] === '('
            ? scanArithmeticExpansion(src, i)
            : scanCommandSubstitution(src, i);
        if (next === -1) return true;
        inWord = true;
        wordPlain = false;
        i = next;
        continue;
      }
      if (src[i + 1] === '{') {
        const next = scanParameterExpansion(src, i);
        if (next === -1) return true;
        inWord = true;
        wordPlain = false;
        i = next;
        continue;
      }
      word += '$';
      inWord = true;
      wordPlain = false;
      i += 1;
      continue;
    }

    if (ch === '#' && !inWord) {
      const newline = src.indexOf('\n', i);
      if (newline === -1) break;
      i = newline;
      continue;
    }

    if (ch === '\n') {
      finalizeWord();
      expectCommand = true;
      i += 1;
      if (heredocs.length > 0 && !consumeHeredocs()) return true;
      continue;
    }

    if (ch === '(') {
      if (src[i + 1] === '(') {
        const next = scanArithmeticCommand(src, i);
        if (next === -1) return true;
        finalizeWord();
        expectCommand = false;
        lastOperator = null;
        i = next;
        continue;
      }
      finalizeWord();
      stack.push('paren');
      expectCommand = true;
      lastOperator = null;
      i += 1;
      continue;
    }

    if (ch === ')') {
      finalizeWord();
      popBlock(stack, 'paren');
      expectCommand = true;
      lastOperator = null;
      i += 1;
      continue;
    }

    if (ch === '{' || ch === '}') {
      const next = src[i + 1];
      const standalone =
        !inWord &&
        (next === undefined || isWhitespace(next) || next === '\n' || next === ';' || next === '|' || next === '&');
      if (standalone && (expectCommand || (ch === '}' && stack.includes('brace')))) {
        word = ch;
        wordPlain = true;
        inWord = true;
        finalizeWord();
        i += 1;
        continue;
      }
      word += ch;
      inWord = true;
      i += 1;
      continue;
    }

    if (ch === '<' || ch === '>') {
      finalizeWord();
      if (ch === '<' && src[i + 1] === '<' && src[i + 2] !== '<') {
        let next = i + 2;
        let stripTabs = false;
        if (src[next] === '-') {
          stripTabs = true;
          next += 1;
        }
        const parsed = parseHeredocDelimiter(src, next);
        if (!parsed) return true;
        heredocs.push({ delimiter: parsed.delimiter, stripTabs });
        lastOperator = null;
        i = parsed.next;
        continue;
      }
      if (ch === '<' && src[i + 1] === '<' && src[i + 2] === '<') {
        i += 3;
      } else if (src[i + 1] === ch || src[i + 1] === '&' || src[i + 1] === '>') {
        i += 2;
      } else {
        i += 1;
      }
      lastOperator = 'redir';
      continue;
    }

    if (ch === ';' || ch === '&' || ch === '|') {
      finalizeWord();
      if (ch === '|' && src[i + 1] === '|') {
        i += 2;
        lastOperator = '||';
      } else if (ch === '&' && src[i + 1] === '&') {
        i += 2;
        lastOperator = '&&';
      } else if (ch === ';' && src[i + 1] === ';') {
        i += 2;
        lastOperator = null;
      } else if (ch === '|') {
        i += 1;
        lastOperator = '|';
      } else {
        i += 1;
        lastOperator = null;
      }
      expectCommand = true;
      continue;
    }

    word += ch;
    inWord = true;
    i += 1;
  }

  finalizeWord();

  if (heredocs.length > 0) return true;
  if (lastOperator === '|' || lastOperator === '&&' || lastOperator === '||' || lastOperator === 'redir') {
    return true;
  }
  return stack.length > 0;
}

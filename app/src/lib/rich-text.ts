/* Safe inline-code tokenizer for authored text rendered by Astro.
 * Returns plain text segments plus code segments; templates render values as
 * text nodes so authored content can never inject HTML.
 */
export interface InlineTextPart {
  kind: 'text' | 'code';
  text: string;
}

export function splitInlineCode(text: string): InlineTextPart[] {
  const parts: InlineTextPart[] = [];
  const pattern = /`([^`]+)`/g;
  let last = 0;
  let match: RegExpExecArray | null;
  while ((match = pattern.exec(text)) !== null) {
    if (match.index > last) {
      parts.push({ kind: 'text', text: text.slice(last, match.index) });
    }
    parts.push({ kind: 'code', text: match[1] });
    last = match.index + match[0].length;
  }
  if (last < text.length) parts.push({ kind: 'text', text: text.slice(last) });
  if (parts.length === 0) parts.push({ kind: 'text', text });
  return parts;
}

export function requireElement<T extends Element>(selector: string, root: ParentNode = document): T {
  const element = root.querySelector<T>(selector);
  if (!element) throw new Error(`missing required element: ${selector}`);
  return element;
}

export function optionalElement<T extends Element>(selector: string, root: ParentNode = document): T | null {
  return root.querySelector<T>(selector);
}

/** Calls onTick with elapsed seconds while the returned stop function is pending. */
export function startElapsedTicker(onTick: (seconds: number) => void, intervalMs = 250): () => void {
  const started = Date.now();
  onTick(0);
  const handle = setInterval(() => onTick((Date.now() - started) / 1000), intervalMs);
  return () => clearInterval(handle);
}

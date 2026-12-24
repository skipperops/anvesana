// Bundle a TypeScript source module for Node unit tests using the esbuild
// version already installed for Vite/Astro.
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import * as esbuild from 'esbuild';

const appRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

export async function loadTsModule(relativePath, options = {}) {
  const entry = path.resolve(appRoot, relativePath);
  const result = await esbuild.build({
    entryPoints: [entry],
    bundle: true,
    format: 'esm',
    platform: options.platform ?? 'node',
    target: 'es2022',
    write: false,
    define: options.define,
    logLevel: 'silent',
  });
  const code = result.outputFiles[0].text;
  const url = 'data:text/javascript;base64,' + Buffer.from(code).toString('base64');
  return import(url);
}

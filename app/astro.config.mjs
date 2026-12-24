import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'astro/config';
import { renderHeadersFile } from './src/lib/security-headers.mjs';

/** Emit dist/_headers from the same policy used by the HTML meta tag. */
function deploymentHeaders() {
  return {
    name: 'anvesana-deployment-headers',
    hooks: {
      'astro:build:done': ({ dir }) => {
        const outDir = fileURLToPath(dir);
        fs.writeFileSync(path.join(outDir, '_headers'), renderHeadersFile(), 'utf8');
      },
    },
  };
}

function normalizeBase(value) {
  if (!value || value === '/') return '/';
  const prefixed = value.startsWith('/') ? value : `/${value}`;
  return prefixed.endsWith('/') ? prefixed.slice(0, -1) : prefixed;
}

export default defineConfig({
  base: normalizeBase(process.env.ANVESANA_BASE_PATH),
  outDir: process.env.ANVESANA_OUT_DIR || './dist',
  output: 'static',
  trailingSlash: 'always',
  build: {
    format: 'directory',
  },
  integrations: [deploymentHeaders()],
});

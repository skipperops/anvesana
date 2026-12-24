/* Production security policy shared by the HTML meta tag, the generated
 * Cloudflare `_headers` file, and the local production preview server.
 * Keep the policy strict: the app is fully self-hosted, loads no remote code,
 * and only needs 'wasm-unsafe-eval' for the zero-import engine module.
 */
export const BASE_CSP_DIRECTIVES = [
  "default-src 'self'",
  "script-src 'self' 'wasm-unsafe-eval'",
  "worker-src 'self'",
  "connect-src 'self'",
  "style-src 'self' 'unsafe-inline'",
  "img-src 'self' data:",
  "font-src 'self'",
  "media-src 'none'",
  "object-src 'none'",
  "frame-src 'none'",
  "base-uri 'self'",
  "form-action 'self'",
];

/** CSP sent as the HTTP header (meta tags ignore frame-ancestors). */
export const CONTENT_SECURITY_POLICY = [...BASE_CSP_DIRECTIVES, "frame-ancestors 'none'"].join('; ');

/** CSP mirrored in the HTML meta tag for defense in depth. */
export const META_CONTENT_SECURITY_POLICY = BASE_CSP_DIRECTIVES.join('; ');

export const SECURITY_HEADERS = {
  'Content-Security-Policy': CONTENT_SECURITY_POLICY,
  'X-Content-Type-Options': 'nosniff',
  'X-Frame-Options': 'DENY',
  'Referrer-Policy': 'strict-origin-when-cross-origin',
  'Permissions-Policy': [
    'accelerometer=()',
    'autoplay=()',
    'camera=()',
    'display-capture=()',
    'encrypted-media=()',
    'fullscreen=(self)',
    'geolocation=()',
    'gyroscope=()',
    'hid=()',
    'microphone=()',
    'midi=()',
    'payment=()',
    'picture-in-picture=()',
    'publickey-credentials-get=()',
    'screen-wake-lock=()',
    'serial=()',
    'usb=()',
    'xr-spatial-tracking=()',
  ].join(', '),
  'Cross-Origin-Opener-Policy': 'same-origin',
  'Cross-Origin-Resource-Policy': 'same-origin',
  'X-DNS-Prefetch-Control': 'off',
  'X-Permitted-Cross-Domain-Policies': 'none',
  'X-XSS-Protection': '0',
  'Strict-Transport-Security': 'max-age=31536000; includeSubDomains',
};

export const IMMUTABLE_CACHE_CONTROL = 'public, max-age=31536000, immutable';

/** Render the Cloudflare Workers/Pages `_headers` file. */
export function renderHeadersFile() {
  const lines = ['/*'];
  for (const [name, value] of Object.entries(SECURITY_HEADERS)) {
    lines.push(`  ${name}: ${value}`);
  }
  lines.push('', '/_astro/*', `  Cache-Control: ${IMMUTABLE_CACHE_CONTROL}`, '');
  return lines.join('\n');
}

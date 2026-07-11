/**
 * Site-wide CORS policy — single source of truth.
 *
 * The API is PUBLIC and CREDENTIAL-LESS (no cookies, no auth), so a fully-permissive
 * policy exposes nothing extra. A wallet calls this cross-origin from the browser.
 */
export const CORS_HEADERS: Record<string, string> = {
  "access-control-allow-origin": "*",
  "access-control-allow-methods": "GET, OPTIONS",
  "access-control-allow-headers": "*",
  "access-control-max-age": "86400",
};

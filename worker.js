export default {
  async fetch(request, env) {
    const response = await env.ASSETS.fetch(request);

    if (!response.ok) return response;

    const res = new Response(response.body, response);
    const url = new URL(request.url);
    const path = url.pathname;

    if (path === "/pkg/app_web.js" || path === "/pkg/app_web_bg.wasm") {
      res.headers.set("Cache-Control", "public, max-age=31536000, immutable");
    } else if (
      path === "/" ||
      path.endsWith(".html") ||
      path === "/pkg/env.js" ||
      path === "/pkg/sentry-config.js" ||
      path === "/scheduler-worker.js"
    ) {
      res.headers.set("Cache-Control", "no-cache");
    } else if (!res.headers.has("Cache-Control")) {
      if (path.endsWith(".wasm")) {
        res.headers.set("Cache-Control", "public, max-age=86400");
      } else if (path.endsWith(".js") || path.endsWith(".css")) {
        res.headers.set("Cache-Control", "public, max-age=3600");
      }
    }

    return res;
  },
};

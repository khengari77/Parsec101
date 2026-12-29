# Deploy

`.github/workflows/deploy.yml` builds the release site, checks it (as the App job does, plus its `_headers`), runs the smoke test, and keeps it as the artifact `parsec101-site`. It then deploys it to the host that the repository variable `P101_HOST` names, and checks the live site with `ci/check-live-site.cjs`. It runs only by hand, on `main` or `deploy`:

```sh
gh workflow run deploy.yml --ref deploy     # or Actions, Deploy, Run workflow
```

If no host variable is set, the deploy jobs are skipped and the run still passes. GitHub Pages (`P101_PAGES`) is described in [ci.md](ci.md#deploy).

What the hosts must do for the site:

- `index.html`, `fixtures/` and `THIRD_PARTY_NOTICES.txt`: `no-cache`.
- Every file whose URL carries its content hash: `immutable` for a year.
- `.wasm`: `application/wasm`, compressed by the host.
- Every file: `nosniff`.
- No COOP/COEP, no SPA fallback (a missing file is a 404), no rewriting of HTML or JS (`index.html` carries SRI hashes).

`ui/scripts/site-headers.cjs` writes these rules into the site as `_headers`, and `ci/check-asset-urls.cjs` checks them.

## Cloudflare (Workers static assets)

The Worker `parsec101` has assets only and no script (`wrangler.jsonc`). Workers static assets is Cloudflare's current path for static sites, and `wrangler deploy` creates the Worker on its first run, so there is no project to make by hand. Requests for static assets are free. `wrangler` 4.173.1 is pinned with its whole tree in `ci/wrangler/package-lock.json`.

One-time owner steps:

1. Make a free account at <https://dash.cloudflare.com/sign-up>. Open **Workers & Pages** once and pick the account's `workers.dev` subdomain. Without one, the first deploy fails.
2. Copy the **Account ID** (Workers & Pages, right-hand column, or the account home's `⋯` menu).
3. Make an API token: **My Profile, API Tokens, Create Token**, template **Edit Cloudflare Workers**. Choose your account under Account Resources and **All zones** under Zone Resources, then create it and copy it.
4. In GitHub, go to **Settings, Environments, New environment** and name it `cloudflare`. Under deployment branches, allow `main` and `deploy`. Add two environment secrets: `CLOUDFLARE_API_TOKEN` (the token) and `CLOUDFLARE_ACCOUNT_ID`.
5. Under **Settings, Secrets and variables, Actions, Variables**, add two repository variables:
   - `P101_HOST` = `cloudflare`
   - `P101_SITE_URL` = `https://parsec101.<subdomain>.workers.dev/` (with the `/` at the end)
6. Run the workflow (above). The `cloudflare` job deploys the site and then checks it at `P101_SITE_URL`.

A custom domain, optional:

1. Add the domain to Cloudflare (**Add a domain**), then change its nameservers at the registrar to the two that Cloudflare gives.
2. When the domain is active, go to **Workers & Pages, parsec101, Settings, Domains & Routes, Add, Custom domain**. Cloudflare makes the DNS record and the certificate. A deploy keeps this domain: `wrangler.jsonc` has no routes for it to replace.
3. Set `P101_SITE_URL` to `https://<domain>/`.
4. Leave Rocket Loader and other features that rewrite HTML or JS off for the zone. They break the SRI hashes.

## CranL (second choice; written, not run)

The `cranl` job uses CranL's REST API with curl. It uploads the site as a tarball without `_headers`, deploys it as a static site with SPA off, purges the CDN, and runs the same live check. The field names in CranL's deploy answer are not documented, so the job refuses an answer that says `failed`, `error` or `timeout`, and leaves the rest to the live check.

One-time owner steps:

1. In CranL, create a static-site app with **SPA fallback off**. A custom domain needs Basic ($4.99/month): add a CNAME from the domain to the app's `cranl.net` address.
2. Add edge rules for the app. CranL doesn't read `_headers`.
   - `Cache-Control: public, max-age=31536000, immutable` on `*/worker/*`, `*/build/*`, `*/ui-*.js`, `*/ui-*_bg.wasm`, `*/p101-codemirror-*.js`, `*/theme-*.css`, `*/base-*.css`, `*/logo-*.svg`.
   - `Cache-Control: no-cache` on `*/`, `*/index.html`, `*/fixtures/*`, `*/THIRD_PARTY_NOTICES.txt`.
   - `X-Content-Type-Options: nosniff` on `*`. Also turn on force HTTPS.
3. Make an API key with the Deploy preset, limited to this app, expiring in 365 days. Rotate it every year.
4. In GitHub, create the environment `cranl` (branches `main` and `deploy`) with the secret `CRANL_API_KEY`. Add these repository variables:
   - `CRANL_APP_ID`
   - `P101_HOST` = `cranl`
   - `P101_SITE_URL` = the app's URL, ending in `/`
5. Run the workflow. On the first run, check that `.wasm` comes back compressed (`curl -sI -H 'Accept-Encoding: br, gzip'`).

# RapidOne bug report relay (not in use: a possible future option)

**Status (Chris, 15 Dec):** for now reporters open the issue on GitHub themselves (they sign in or register),
so `REPORT_RELAY_URL` stays empty and this Worker is not deployed. Kept here in case sending straight from
the app is wanted later.

The app's **Reporting** form (title bar, `src/components/BugReport.tsx`) posts here. This Cloudflare Worker
holds the GitHub token and files the report as an issue on the public `crispin81/RapidOne` repo, so the app
itself carries no secret and reporters need no GitHub account.

What it does: checks the report (summary, what happened, optional steps/expected, the details the reporter left
ticked), cuts every field to size, defuses `@mentions`, drops anything that fills the hidden `website` field
(a bot trap), limits each sender to 3 reports a minute and everyone together to 20 a minute, then opens the
issue titled `[App report] …` and answers with its number and link.

Until it's deployed, `REPORT_RELAY_URL` in `BugReport.tsx` is empty and the form opens a filled-in GitHub
new-issue page in the browser instead (the reporter then needs a GitHub account). The same page is offered
whenever the relay fails (offline, rate limit, GitHub error).

## Setting it up (once)

1. **Token.** github.com → your picture → Settings → Developer settings → Personal access tokens →
   **Fine-grained tokens** → Generate new token.
   - Name: `RapidOne bug report relay`
   - Expiration: the longest offered (note the date; reports stop when it runs out)
   - Repository access: **Only select repositories** → `crispin81/RapidOne`
   - Permissions → Repository permissions → **Issues: Read and write** (nothing else)
   - Generate, and copy the token.
2. **Worker.** In this folder (`relay/bug-report`):
   ```
   npx wrangler login
   npx wrangler deploy
   npx wrangler secret put GITHUB_TOKEN
   ```
   Paste the token when asked. `deploy` prints the Worker's address,
   `https://rapidone-bug-report.<your-subdomain>.workers.dev`.
3. **App.** Put that address in `REPORT_RELAY_URL` (`src/components/BugReport.tsx`). The form's button then
   reads "Send report".

Test without a real token: `npx wrangler dev --var GITHUB_TOKEN:fake` and POST to `http://localhost:8787`
(GitHub answers 401, so the Worker replies 502 "GitHub didn't take the report").

// RapidOne bug report relay. POST JSON { title, what, steps, expected, details: [{label, value}], website }
// and it opens an issue on env.REPO with the GITHUB_TOKEN secret (a fine-grained token: Issues read/write
// on that one repo only). The token never leaves Cloudflare; the app holds no secret.

const LIMITS = { title: 120, what: 4000, steps: 3000, expected: 1500, label: 40, value: 200, details: 8 };

const CORS = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Methods": "POST, OPTIONS",
  "Access-Control-Allow-Headers": "Content-Type",
  "Access-Control-Max-Age": "86400",
};

function reply(status, data) {
  return new Response(JSON.stringify(data), { status, headers: { "Content-Type": "application/json", ...CORS } });
}

/** Plain text, cut to size, with @mentions and #refs defused so a report can't ping people or link issues. */
function clean(v, max) {
  if (typeof v !== "string") return "";
  return v
    .replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f]/g, "")
    .slice(0, max)
    .replace(/@(?=[A-Za-z0-9-])/g, "@​")
    .trim();
}

export default {
  async fetch(request, env) {
    if (request.method === "OPTIONS") return new Response(null, { status: 204, headers: CORS });
    if (request.method !== "POST") return reply(405, { error: "POST only" });
    if (!env.GITHUB_TOKEN) return reply(500, { error: "Relay not set up (no GITHUB_TOKEN secret)" });

    const ip = request.headers.get("CF-Connecting-IP") || "unknown";
    const [mine, all] = await Promise.all([
      env.PER_SENDER.limit({ key: ip }),
      env.ALL_SENDERS.limit({ key: "all" }),
    ]);
    if (!mine.success || !all.success) return reply(429, { error: "Too many reports just now. Please try again in a minute." });

    const raw = await request.text();
    if (raw.length > 20000) return reply(413, { error: "Report too long" });
    let r;
    try {
      r = JSON.parse(raw);
    } catch {
      return reply(400, { error: "Not JSON" });
    }
    // Honeypot: a hidden field people never fill in.
    if (r.website) return reply(200, { ok: true });

    const title = clean(r.title, LIMITS.title) || "Bug report";
    const what = clean(r.what, LIMITS.what);
    if (!what) return reply(400, { error: "Say what happened" });
    const steps = clean(r.steps, LIMITS.steps);
    const expected = clean(r.expected, LIMITS.expected);
    const details = (Array.isArray(r.details) ? r.details : [])
      .slice(0, LIMITS.details)
      .map((d) => [clean(d?.label, LIMITS.label), clean(d?.value, LIMITS.value)])
      .filter(([l, v]) => l && v);

    const parts = [`### What happened\n${what}`];
    if (steps) parts.push(`### Steps to make it happen\n${steps}`);
    if (expected) parts.push(`### What I expected\n${expected}`);
    if (details.length) parts.push(`### Details\n${details.map(([l, v]) => `- ${l}: ${v}`).join("\n")}`);
    parts.push("_Sent from RapidOne's Reporting form._");

    const gh = await fetch(`https://api.github.com/repos/${env.REPO}/issues`, {
      method: "POST",
      headers: {
        Authorization: `Bearer ${env.GITHUB_TOKEN}`,
        Accept: "application/vnd.github+json",
        "X-GitHub-Api-Version": "2022-11-28",
        "User-Agent": "rapidone-bug-report-relay",
        "Content-Type": "application/json",
      },
      body: JSON.stringify({ title: `[App report] ${title}`, body: parts.join("\n\n") }),
    });
    if (!gh.ok) {
      console.log("GitHub said", gh.status, await gh.text());
      return reply(502, { error: "GitHub didn't take the report" });
    }
    const issue = await gh.json();
    return reply(201, { ok: true, number: issue.number, url: issue.html_url });
  },
};

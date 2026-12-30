// Tells the private Discord channel about new feedback.
const ALLOWED = /^https:\/\/(?:\w+\.)?discord(?:app)?\.com\/api\/webhooks\//;

export async function tell(env, page, { text, version, system }) {
  const to = env.DISCORD_WEBHOOK?.trim();
  if (!to) return;
  try {
    if (!ALLOWED.test(to)) throw new Error("DISCORD_WEBHOOK is no Discord webhook");
    const answer = await fetch(to, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        allowed_mentions: { parse: [] },
        embeds: [{ title: "New feedback", url: page, description: plain(text), color: 0xf2e3a9, footer: { text: `${version} · ${system}` } }],
      }),
    });
    await answer.body?.cancel();
    if (!answer.ok) throw new Error(`Discord said ${answer.status}`);
  } catch (error) {
    // The address of the webhook is a secret, so only the kind of problem is written down.
    console.error(JSON.stringify({ message: "no ping", error: String(error.message).replaceAll(to, "the webhook") }));
  }
}

/** Shows the text as it was written: no hidden links, no big letters, no pings. */
export const plain = (text) => text.replace(/[\\*_~`|<>[\]()#@]/g, "\\$&");

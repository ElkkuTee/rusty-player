# Feedback inbox

Takes the feedback from the app, pings Discord and shows everything on a private page. It runs on Cloudflare's free plan.

| File | What it does |
|---|---|
| `src/limits.js` | How often someone can send. The numbers are at the top |
| `src/server.js` | Takes, checks and saves the feedback |
| `src/page.js` | The private page |
| `src/door.js` | The password of the page |
| `src/discord.js` | The ping |
| `config.mjs` | Name, database and clean-up times for Cloudflare |

## Change something

You need Node.js 22.19 or newer and Cloudflare's tool: `npm install --global cf`

```powershell
node --test
```

```powershell
cf auth login
```

```powershell
node build.mjs; cf deploy --prebuilt --no-provision
```

```powershell
cf auth logout
```

An update keeps the secrets and the messages.

## Secrets

They're only on Cloudflare: **Workers & Pages > rusty-player-feedback > Settings > Runtime variables and secrets**.

| Name | What it is |
|---|---|
| `PAGE_PASSWORD` | The password of the page, 12 letters or more. A new one signs everybody out |
| `DISCORD_WEBHOOK` | The webhook of the Discord channel. Without it there is no ping |
| `SCRAMBLE_KEY` | A long random text that scrambles the internet addresses |

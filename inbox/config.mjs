// What Cloudflare has to know about the server. Passwords are not in here, see README.md.
export default {
  name: "rusty-player-feedback",
  compatibilityDate: "2026-12-17",
  workersDev: true,
  previewUrls: false,
  env: {
    DB: { type: "d1", id: "11409855-2ad9-45bb-a54f-f0cc0bbcfed0" }, // rusty-player-feedback, kept in the EU
  },
  // Forgets the scrambled addresses, also when nobody sends anything.
  triggers: [{ type: "scheduled", schedule: "*/10 * * * *" }],
  // Only problems are written down. Notes about every visit would hold internet addresses.
  observability: { logs: { enabled: true, invocationLogs: false }, traces: { enabled: false } },
};

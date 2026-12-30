// Puts the server in the folder that `cf deploy --prebuilt` sends. There is nothing to install or bundle.
import { cp, mkdir, readdir, rm, writeFile } from "node:fs/promises";
import config from "./config.mjs";

const here = (path) => new URL(path, import.meta.url);
const out = here("./.cloudflare/output/v1/");
const worker = new URL("workers/default/", out);

await rm(out, { recursive: true, force: true });
await mkdir(worker, { recursive: true });
await cp(here("./src/"), new URL("bundle/", worker), { recursive: true });
const modules = Object.fromEntries((await readdir(here("./src/"))).map((name) => [name, { type: "esm" }]));
await writeFile(new URL("worker.config.json", worker), JSON.stringify({ ...config, manifest: { type: "complete", mainModule: "server.js", modules } }));
await writeFile(new URL("config.json", out), JSON.stringify({ buildContext: { isPreview: false, mode: "production" } }));

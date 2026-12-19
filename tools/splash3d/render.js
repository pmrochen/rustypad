// Renders the installer splash's 3-D logo (scene.html) into tools/make-icon/splash/: logo-3d.png
// (the lit logo with its bloom, on black) and logo-3d-mask.png (white where the logo is), both
// 1040 × 600, the splash at twice its size. Then `cargo run -p make-icon` puts them on the splash.
// With --banner it renders the README banner's: banner-3d.png and banner-3d-mask.png, 2560 × 600,
// the logo where and as big as make-icon's banner has it (BANNER below, the same as there).
//
//     cd tools/splash3d && npm install && node render.js && node render.js --banner
//
// Needs Node and Chrome (or Chromium): set CHROME to its path when it is not in the usual place.
// WebGL runs in software (SwiftShader), so no graphics card is needed and the result is the same
// everywhere. Done after changing crates/rp-app/assets/rustypad-graphite.svg or the scene. Only
// the logo's shapes are read (the scene has its own colours), so the splash stays graphite whatever
// colours make-icon gives the app's icon. The pictures are committed, so make-icon itself needs
// neither Node nor Chrome.

const http = require("http");
const fs = require("fs");
const os = require("os");
const path = require("path");
const { spawn } = require("child_process");

const here = __dirname;
const root = path.resolve(here, "..", "..");
const three = path.join(here, "node_modules", "three");
const out = path.join(root, "tools", "make-icon", "splash");
const files = {
  "/": path.join(here, "scene.html"),
  "/logo.svg": path.join(root, "crates", "rp-app", "assets", "rustypad-graphite.svg"),
};
const types = { ".html": "text/html", ".js": "text/javascript", ".svg": "image/svg+xml" };

// the banner: its width, the logo's middle and how much bigger the logo is than on the splash
// (tools/make-icon's BANNER, in the splash's pixels)
const BANNER = { w: 1280, x: 428, y: 146, zoom: 1.25 };
const banner = process.argv.includes("--banner");
const prefix = banner ? "banner-3d" : "logo-3d";
const query = banner ? `?${new URLSearchParams(BANNER)}` : "";
const size = banner ? `${BANNER.w * 2},600` : "1040,600";

function chrome() {
  if (process.env.CHROME) return process.env.CHROME;
  const known = {
    win32: [
      "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
      "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
    ],
    darwin: ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"],
    linux: ["/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser"],
  }[process.platform] || [];
  const found = known.find((p) => fs.existsSync(p));
  if (!found) throw new Error("Chrome not found: set CHROME to its path");
  return found;
}

if (!fs.existsSync(three)) throw new Error("three.js is missing: run `npm install` in tools/splash3d first");
fs.mkdirSync(out, { recursive: true });
const profile = fs.mkdtempSync(path.join(os.tmpdir(), "rp-splash3d-"));
let browser;

const server = http.createServer((req, res) => {
  const url = new URL(req.url, "http://x");
  if (req.method === "POST") {
    let body = "";
    req.on("data", (c) => (body += c));
    req.on("end", () => {
      const name = { "/logo": `${prefix}.png`, "/mask": `${prefix}-mask.png` }[url.pathname];
      if (name) {
        fs.writeFileSync(path.join(out, name), Buffer.from(body.split(",")[1], "base64"));
        console.log("wrote", path.join(out, name));
      }
      res.end("ok");
      if (url.pathname === "/done") {
        browser.kill();
        server.close();
        setTimeout(() => fs.rmSync(profile, { recursive: true, force: true }), 500);
      }
    });
    return;
  }
  let file = files[url.pathname];
  if (!file && url.pathname.startsWith("/three/")) {
    file = path.join(three, path.normalize(url.pathname.slice(7)));
    if (!file.startsWith(three)) file = undefined;
  }
  if (!file || !fs.existsSync(file)) {
    res.statusCode = 404;
    return res.end();
  }
  res.setHeader("Content-Type", types[path.extname(file)] || "application/octet-stream");
  fs.createReadStream(file).pipe(res);
});

server.listen(0, "127.0.0.1", () => {
  const { port } = server.address();
  const args = [
    "--headless=new", `--user-data-dir=${profile}`, "--no-first-run", "--no-default-browser-check",
    "--enable-unsafe-swiftshader", "--use-angle=swiftshader", `--window-size=${size}`,
    `http://127.0.0.1:${port}/${query}`,
  ];
  // (Chrome refuses to run as root without it, as in containers)
  if (process.platform === "linux") args.unshift("--no-sandbox");
  browser = spawn(chrome(), args, { stdio: "ignore" });
  setTimeout(() => {
    console.error("the scene did not finish in 120 s");
    browser.kill();
    process.exit(1);
  }, 120_000).unref();
});

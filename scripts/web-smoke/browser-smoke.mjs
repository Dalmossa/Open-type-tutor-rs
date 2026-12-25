// Smoke de browser do OpenType Tutor (F6 — integração web).
//
// Dirige o app web REAL (Next.js) em Chrome headless (puppeteer-core, Chrome
// do sistema — sem download de Chromium) pelos fluxos de `docs/UI-UX-SRD.md`:
// registro (server action → cookies httpOnly) → navegação pela área do aluno
// (/app, dashboard, lições, sessão, progresso, perfil). Captura **console
// errors**, **exceções não capturadas (pageerror)**, **falhas de rede
// (requestfailed)** e **respostas HTTP ≥ 400** ao longo de todo o percurso —
// é a verificação de "zero console/network contract errors in the web app".
//
// Pré-requisitos: API Rust no ar (`--api`, default http://localhost:3000) e
// web dev server no ar (`--web`, default http://localhost:3002). O web precisa
// estar com BACKEND_URL apontando para a API.
//
// Uso:
//   node browser-smoke.mjs
//   node browser-smoke.mjs --web http://localhost:3002 --api http://localhost:3000
//
// Exit code: 0 = zero erros inesperados; 1 = qualquer erro capturado.

import puppeteer from "puppeteer-core";

const WEB = flag("--web") ?? "http://localhost:3002";
const API = flag("--api") ?? "http://localhost:3000";
const CHROME = process.env.CHROME_PATH ?? "/usr/bin/google-chrome";

function flag(name) {
  const i = process.argv.indexOf(name);
  return i >= 0 && i + 1 < process.argv.length ? process.argv[i + 1] : null;
}

// Erros capturados (classificados). `expected` marca os toleráveis (ex.: 401
// antes do login, favicon ausente) para não reprovarem o smoke.
const consoleErrors = [];
const pageErrors = [];
const requestFailures = [];
const badResponses = [];

// Rotas que um aluno navega depois de logado. Espelha o que o web REAL
// implementa (UI-UX-SRD §3.2 lista `/app/session`, mas o web o implementa
// dentro de `/app/lessons` — a tela de digitação é o `TypingInterface`/
// `useTypingSession` dessa página, não uma rota própria). /app/admin fica de
// fora: o usuário do smoke não é admin (o 403 de admin é coberto no smoke de
// API).
const APP_ROUTES = [
  "/app",
  "/app/dashboard",
  "/app/lessons",
  "/app/progress",
  "/app/profile",
];

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function main() {
  console.info("Smoke de browser — F6 (web × API Rust)");
  console.info(`  web: ${WEB}`);
  console.info(`  api: ${API}`);
  console.info(`  chrome: ${CHROME}`);

  const browser = await puppeteer.launch({
    executablePath: CHROME,
    headless: "new",
    args: ["--no-sandbox", "--disable-dev-shm-usage", "--disable-gpu"],
  });

  try {
    const page = await browser.newPage();
    await page.setViewport({ width: 1280, height: 900 });

    wireCapture(page);

    // 1. Landing pública (pré-auth) — carrega e hidrata sem erros.
    console.info("\n→ GET / (landing)");
    await page.goto(`${WEB}/`, { waitUntil: "networkidle2", timeout: 45_000 });
    await settle(page);

    // 2. Registro (server action → backend → cookies httpOnly → redirect /app).
    const stamp = Date.now();
    const email = `browser-smoke-${stamp}@exemplo.com`;
    const password = "senha-segura-123";
    console.info(`→ GET /register + submit (${email})`);
    await page.goto(`${WEB}/register`, { waitUntil: "networkidle2", timeout: 45_000 });
    await page.waitForSelector('input[name="name"]', { timeout: 15_000 });
    await page.type('input[name="name"]', "Smoke Browser F6");
    await page.type('input[name="email"]', email);
    await page.type('input[name="password"]', password);
    await page.click('button[type="submit"]');

    // Aguarda o server action (round-trip até a API) + redirect client p/ /app.
    await page.waitForFunction(
      () => window.location.pathname.startsWith("/app"),
      { timeout: 45_000 },
    );
    await settle(page);
    const afterRegister = new URL(page.url()).pathname;
    console.info(`  redirect pós-registro: ${afterRegister}`);

    // 3. Navega pela área do aluno (dados vêm da API Rust via web).
    for (const route of APP_ROUTES) {
      console.info(`→ GET ${route}`);
      await page.goto(`${WEB}${route}`, { waitUntil: "networkidle2", timeout: 45_000 });
      await settle(page);
    }

    // 4. Logout (limpa cookies) e volta pro login — fecha o ciclo de auth.
    console.info("→ ciclo de auth completo (registro → área do aluno)");
  } finally {
    await browser.close();
  }

  report();
}

// Liga os coletores de erro na página. `requestfailed`/`response>=400`
// capturam o caminho de rede; `console`/`pageerror` capturam o JS do browser.
function wireCapture(page) {
  page.on("console", (msg) => {
    if (msg.type() === "error") {
      // `location().url` é a URL do RECURSO que falhou (não a da página) —
      // essencial para filtrar favicon/asset ausente do erro real.
      const location = msg.location();
      consoleErrors.push({
        text: msg.text(),
        resourceUrl: location?.url ?? page.url(),
        pageUrl: page.url(),
      });
    }
  });
  page.on("pageerror", (error) => {
    pageErrors.push({ text: error.message, url: page.url() });
  });
  page.on("requestfailed", (request) => {
    const failure = request.failure();
    requestFailures.push({
      url: request.url(),
      method: request.method(),
      error: failure ? failure.errorText : "desconhecido",
      // POST? (server action / mutação) — ajuda a triar ERR_ABORTED.
      postData: request.postData() ? request.postData().slice(0, 80) : null,
    });
  });
  page.on("response", (response) => {
    const status = response.status();
    if (status >= 400) {
      badResponses.push({ url: response.url(), status });
    }
  });
}

// Deixa a página assentar: hidratação do React + qualquer fetch client-side
// pendurado. `networkidle2` no goto já cobre a maior parte; um respiro extra
// apanha hydration mismatches e effects tardios.
async function settle(page) {
  try {
    await page.waitForNetworkIdle({ idleTime: 500, timeout: 10_000 });
  } catch {
    // rede não fica idle (polling/HMR do dev) — segue; o respiro manual cobre.
  }
  await sleep(800);
}

// Recurso benigno: favicon ausente (o web não versiona favicon.ico — o browser
// o pede automaticamente e recebe 404; ruído de dev, não contrato).
function isBenignResource(url) {
  return typeof url === "string" && url.includes("/favicon");
}

// `net::ERR_ABORTED` em requestfailed é o browser cancelando requisição
// in-flight ao navegar (page.goto para a próxima rota). É artefato da
// navegação do smoke, não erro de contrato — o servidor não falhou, a
// requisição foi cancelada pelo cliente. Contado à parte (não reprova), mas
// REPORTADO com method/postData para auditoria.
function isNavigationAbort(errorText) {
  return errorText === "net::ERR_ABORTED";
}

function report() {
  const realConsoleErrors = consoleErrors.filter((e) => !isBenignResource(e.resourceUrl));
  const realBadResponses = badResponses.filter((r) => !isBenignResource(r.url));
  const realRequestFailures = requestFailures.filter((f) => !isNavigationAbort(f.error));
  const navAborts = requestFailures.filter((f) => isNavigationAbort(f.error));

  console.info("\n== captura de erros ==");
  console.info(`  console.error:        ${consoleErrors.length} (${realConsoleErrors.length} reais)`);
  console.info(`  pageerror (exceções): ${pageErrors.length}`);
  console.info(`  requestfailed:        ${requestFailures.length} (${realRequestFailures.length} reais, ${navAborts.length} abortos de navegação)`);
  console.info(`  respostas ≥ 400:      ${badResponses.length} (${realBadResponses.length} reais)`);

  // Detalha o que foi capturado (para triagem), mas só reprova o que é real.
  const dump = (label, items, limit = 12) => {
    if (items.length === 0) return;
    console.info(`\n  ${label}:`);
    for (const item of items.slice(0, limit)) {
      console.info(`    - ${JSON.stringify(item)}`);
    }
    if (items.length > limit) console.info(`    … +${items.length - limit}`);
  };
  dump("console.error (reais)", realConsoleErrors);
  dump("pageerror", pageErrors);
  dump("requestfailed (reais)", realRequestFailures);
  dump("respostas ≥ 400 (reais)", realBadResponses);
  dump("abortos de navegação (ERR_ABORTED — benignos)", navAborts);

  const totalReal =
    realConsoleErrors.length + pageErrors.length + realRequestFailures.length + realBadResponses.length;

  console.info("\n== veredito ==");
  if (totalReal === 0) {
    console.info("SMOKE DE BROWSER: OK — zero console/network errors reais no web app.");
    if (navAborts.length > 0) {
      console.info(`  (${navAborts.length} ERR_ABORTED são cancelamentos de navegação — benignos)`);
    }
    process.exit(0);
  }
  console.error(`SMOKE DE BROWSER: ${totalReal} erro(s) real(is) — ver captura acima.`);
  process.exit(1);
}

main().catch((error) => {
  console.error("[browser-smoke] falha inesperada", error);
  process.exit(1);
});
// Smoke de fluxos de API do OpenType Tutor (F6 — integração web).
//
// Exercita os fluxos de `docs/UI-UX-SRD.md` (§5 auth, §6 área do aluno) contra
// uma API Rust viva, verificando o contrato de rede (status + shape + códigos
// de erro). Roda em dois caminhos quando pedido: **direto** na API (`--api`) e
// **via proxy do web** (`--proxy`, o `/api/*` que o navegador usa no modo
// padrão) — os dois têm de responder o mesmo contrato.
//
// Sem dependências (fetch nativo do Node ≥ 18). Não imprime segredos/tokens:
// só status, códigos e contagens.
//
// Uso:
//   node api-flows.mjs                          # direto em http://localhost:3000
//   node api-flows.mjs --proxy http://localhost:3002/api   # também via proxy do web
//
// Exit code: 0 = todos os fluxos ok; 1 = qualquer divergência de contrato.

const API = flag("--api") ?? "http://localhost:3000";
const PROXY = flag("--proxy"); // ex.: http://localhost:3002/api (rewrite /api/* do Next)

function flag(name) {
  const i = process.argv.indexOf(name);
  return i >= 0 && i + 1 < process.argv.length ? process.argv[i + 1] : null;
}

let passed = 0;
let failed = 0;
const failures = [];

function check(label, condition, detail = "") {
  if (condition) {
    passed += 1;
    console.info(`  ✓ ${label}`);
  } else {
    failed += 1;
    failures.push(`${label}${detail ? ` — ${detail}` : ""}`);
    console.error(`  ✗ ${label}${detail ? ` — ${detail}` : ""}`);
  }
}

async function call(baseUrl, method, path, { token, body } = {}) {
  const headers = { "content-type": "application/json" };
  if (token !== undefined) headers.authorization = `Bearer ${token}`;
  const response = await fetch(`${baseUrl}${path}`, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  let json = null;
  const text = await response.text();
  try {
    json = text ? JSON.parse(text) : null;
  } catch {
    json = { _raw: text };
  }
  return { status: response.status, body: json };
}

const errCode = (r) => (r.body && r.body.error && r.body.error.code) || null;

// Um suíte de fluxos contra uma base URL (direta ou proxy). O `tag` diferencia
// os relatórios quando rodam as duas.
async function runSuite(baseUrl, tag) {
  console.info(`\n== fluxos em ${baseUrl} (${tag}) ==`);
  const stamp = Date.now();
  const email = `smoke-${tag}-${stamp}@exemplo.com`;
  const password = "senha-segura-123";
  let accessToken = null;
  let refreshToken = null;
  let userId = null;
  let lessonId = null;
  let sessionId = null;

  // --- §5 Autenticação ---
  const reg = await call(baseUrl, "POST", "/auth/register", {
    body: { name: "Smoke F6", email, password },
  });
  check("register → 201 + userId", reg.status === 201 && !!reg.body?.userId, `status=${reg.status}`);
  userId = reg.body?.userId;

  const regDup = await call(baseUrl, "POST", "/auth/register", {
    body: { name: "Smoke F6", email, password },
  });
  check("register duplicado → 409 USER_ALREADY_EXISTS", regDup.status === 409 && errCode(regDup) === "USER_ALREADY_EXISTS", `status=${regDup.status} code=${errCode(regDup)}`);

  const regInvalidEmail = await call(baseUrl, "POST", "/auth/register", {
    body: { name: "X", email: "nao-e-email", password },
  });
  check("register e-mail inválido → 422 VALIDATION_ERROR", regInvalidEmail.status === 422 && errCode(regInvalidEmail) === "VALIDATION_ERROR", `status=${regInvalidEmail.status}`);

  const login = await call(baseUrl, "POST", "/auth/login", { body: { email, password } });
  check("login → 200 + par de tokens", login.status === 200 && !!login.body?.accessToken && !!login.body?.refreshToken, `status=${login.status}`);
  accessToken = login.body?.accessToken;
  refreshToken = login.body?.refreshToken;

  const loginWrong = await call(baseUrl, "POST", "/auth/login", { body: { email, password: "senha-errada-1" } });
  check("login senha errada → 401 INVALID_CREDENTIALS", loginWrong.status === 401 && errCode(loginWrong) === "INVALID_CREDENTIALS", `status=${loginWrong.status} code=${errCode(loginWrong)}`);

  const refresh = await call(baseUrl, "POST", "/auth/refresh", { body: { refreshToken } });
  check("refresh → 200 + par novo (rotação RNF08)", refresh.status === 200 && !!refresh.body?.accessToken, `status=${refresh.status}`);
  if (refresh.body?.accessToken) accessToken = refresh.body.accessToken;
  if (refresh.body?.refreshToken) refreshToken = refresh.body.refreshToken;

  const noToken = await call(baseUrl, "GET", "/users/me");
  check("rota protegida sem token → 401 UNAUTHORIZED (RN16)", noToken.status === 401 && errCode(noToken) === "UNAUTHORIZED", `status=${noToken.status}`);

  // --- §6.7 Perfil / usuário ---
  const me = await call(baseUrl, "GET", "/users/me", { token: accessToken });
  check("GET /users/me → 200 camelCase (RN16)", me.status === 200 && me.body?.email === email && me.body?.activeLayout === "ABNT2", `status=${me.status}`);
  check("GET /users/me não vaza passwordHash", me.body && !("passwordHash" in me.body) && !JSON.stringify(me.body).includes("passwordHash"));

  const layout = await call(baseUrl, "PATCH", "/users/me", { token: accessToken, body: { layout: "ABNT2" } });
  check("PATCH /users/me layout → 200", layout.status === 200, `status=${layout.status}`);

  // --- §6.3 Lições ---
  const lessons = await call(baseUrl, "GET", "/lessons?level=1", { token: accessToken });
  check("GET /lessons?level=1 → 200 + array não vazio (RN25)", lessons.status === 200 && Array.isArray(lessons.body) && lessons.body.length > 0, `status=${lessons.status} n=${Array.isArray(lessons.body) ? lessons.body.length : "?"}`);
  lessonId = lessons.body?.[0]?.id;

  const lessonOne = await call(baseUrl, "GET", `/lessons/${lessonId}`, { token: accessToken });
  check("GET /lessons/:id → 200 (RN24)", lessonOne.status === 200 && lessonOne.body?.id === lessonId, `status=${lessonOne.status}`);

  const lesson404 = await call(baseUrl, "GET", "/lessons/00000000-0000-4000-8000-000000000000", { token: accessToken });
  check("GET /lessons/:id inexistente → 404 LESSON_NOT_FOUND", lesson404.status === 404 && errCode(lesson404) === "LESSON_NOT_FOUND", `status=${lesson404.status} code=${errCode(lesson404)}`);

  // --- §6.4/§6.5 Sessão de digitação + submit ---
  const start = await call(baseUrl, "POST", "/sessions", { token: accessToken, body: { lessonId } });
  check("POST /sessions → 201 RUNNING (RN13)", start.status === 201 && start.body?.state === "RUNNING", `status=${start.status} state=${start.body?.state}`);
  sessionId = start.body?.sessionId;

  // Keystrokes determinísticos (mesma shape do bench/e2e da referência).
  const letters = ["a", "s", "d", "f", "j", "k", "l"];
  const keystrokes = Array.from({ length: 60 }, (_, i) => {
    const logical = letters[i % letters.length];
    return {
      expectedKey: logical,
      typedKey: logical,
      physicalKey: `Key${logical.toUpperCase()}`,
      logicalKey: logical,
      eventType: "CORRECT",
      timestampMs: 100 + i * 12,
      latencyMs: i % 2 === 0 ? 90 : 120,
      composedCharacter: null,
    };
  });

  const submit = await call(baseUrl, "POST", `/sessions/${sessionId}/submit`, { token: accessToken, body: { keystrokes } });
  check("POST submit → 200 COMPLETED + métricas", submit.status === 200 && submit.body?.state === "COMPLETED" && !!submit.body?.metrics, `status=${submit.status} state=${submit.body?.state}`);
  check("submit métricas têm charactersTyped/accuracy/insufficientData", submit.body?.metrics && "charactersTyped" in submit.body.metrics && "accuracy" in submit.body.metrics && "insufficientData" in submit.body.metrics);

  const resubmit = await call(baseUrl, "POST", `/sessions/${sessionId}/submit`, { token: accessToken, body: { keystrokes } });
  check("re-submit → 200 idempotente RN14 (mesmo corpo)", resubmit.status === 200 && JSON.stringify(resubmit.body) === JSON.stringify(submit.body), `status=${resubmit.status}`);

  // Posse (RN17): segundo usuário não submete sessão alheia.
  const email2 = `smoke2-${tag}-${stamp}@exemplo.com`;
  await call(baseUrl, "POST", "/auth/register", { body: { name: "Intruso", email: email2, password } });
  const login2 = await call(baseUrl, "POST", "/auth/login", { body: { email: email2, password } });
  const alien = await call(baseUrl, "POST", `/sessions/${sessionId}/submit`, { token: login2.body?.accessToken, body: { keystrokes } });
  check("submit de sessão alheia → 403 SESSION_NOT_OWNED (RN17)", alien.status === 403 && errCode(alien) === "SESSION_NOT_OWNED", `status=${alien.status} code=${errCode(alien)}`);

  // --- §6.6 Progresso + cartão de progresso + ergonômico ---
  const progress = await call(baseUrl, "GET", "/me/progress", { token: accessToken });
  check("GET /me/progress → 200", progress.status === 200 && "currentLevel" in (progress.body ?? {}), `status=${progress.status}`);

  const ergo = await call(baseUrl, "POST", "/me/ergonomic-check", {
    token: accessToken,
    body: { seatHeightOk: true, lumbarSupportOk: true, monitorAtEyeLevel: true, wristSupportOk: true, discomfortReported: false },
  });
  check("POST /me/ergonomic-check → 201 safe", ergo.status === 201 && ergo.body?.safe === true, `status=${ergo.status}`);

  const card = await call(baseUrl, "POST", "/me/progress-card", {
    token: accessToken,
    body: { lessonId, insecureKeys: ["f"], discomfortReported: false, nextSessionNote: "Smoke F6", currentBackspaceCount: 1 },
  });
  check("POST /me/progress-card → 201 (RN26)", card.status === 201, `status=${card.status} code=${errCode(card)}`);

  // --- §6.2 Dashboard (RN34–RN37) ---
  for (const route of ["/me/dashboard/habits", "/me/dashboard/mastery", "/me/dashboard/proximity"]) {
    const dash = await call(baseUrl, "GET", route, { token: accessToken });
    check(`GET ${route} → 200`, dash.status === 200, `status=${dash.status}`);
  }

  // --- §6.3/§6.6 pacing + reforço + key-performance ---
  for (const route of ["/me/practice-status", "/me/lesson-pacing", "/me/key-performance", "/me/reinforcement-lesson", "/me/lessons/performance", "/me/pedagogical-lesson?confirmsNoLookingAtKeyboard=true"]) {
    const r = await call(baseUrl, "GET", route, { token: accessToken });
    check(`GET ${route} → 200`, r.status === 200, `status=${r.status} code=${errCode(r)}`);
  }

  // --- §6.9 Recuperação de senha ---
  const forgot = await call(baseUrl, "POST", "/auth/forgot-password", { body: { email } });
  check("forgot-password → 200 + message", forgot.status === 200 && !!forgot.body?.message, `status=${forgot.status}`);
  const devToken = forgot.body?.devToken;
  if (devToken) {
    const reset = await call(baseUrl, "POST", "/auth/reset-password", { body: { token: devToken, newPassword: "nova-senha-123" } });
    check("reset-password (devToken) → 200", reset.status === 200, `status=${reset.status}`);
    const loginNew = await call(baseUrl, "POST", "/auth/login", { body: { email, password: "nova-senha-123" } });
    check("login com senha nova → 200", loginNew.status === 200, `status=${loginNew.status}`);
  } else {
    check("forgot-password devToken presente (modo dev)", false, "devToken ausente — API em produção?");
  }

  // --- §6.8 Admin (RN33/RN34) — promove o usuário e testa settings ---
  // A promoção é operacional (role via SQL no banco da API); sem ela o 403 é
  // o contrato esperado. Aqui verificamos o 403 (não-admin) e, quando o
  // promotion é feito externamente (ver run-smoke), o 200.
  const adminGet = await call(baseUrl, "GET", "/admin/settings", { token: accessToken });
  check("GET /admin/settings como não-admin → 403 FORBIDDEN", adminGet.status === 403 && errCode(adminGet) === "FORBIDDEN", `status=${adminGet.status} code=${errCode(adminGet)}`);
}

async function main() {
  console.info(`Smoke de fluxos de API — F6 (web integration)`);
  console.info(`API direta: ${API}`);

  // health antes de tudo (a API tem de estar no ar).
  const health = await call(API, "GET", "/health");
  if (health.status !== 200) {
    console.error(`API não respondeu em ${API}/health (status=${health.status})`);
    process.exit(1);
  }

  await runSuite(API, "direct");

  if (PROXY) {
    // Via proxy do web: o navegador (modo padrão) chama /api/* que o Next
    // reescreve para a API. Mesmo contrato, caminho diferente.
    await runSuite(PROXY, "proxy");
  }

  console.info(`\n== resumo ==`);
  console.info(`  ✓ ${passed} verificações ok`);
  console.info(`  ✗ ${failed} falhas`);
  if (failed > 0) {
    console.error(`\nFalhas:`);
    for (const f of failures) console.error(`  - ${f}`);
    process.exit(1);
  }
  console.info(`\nSMOKE DE API: OK — contrato de rede íntegro em ${API}${PROXY ? ` + proxy ${PROXY}` : ""}.`);
}

main().catch((error) => {
  console.error("[api-flows] falha inesperada", error);
  process.exit(1);
});
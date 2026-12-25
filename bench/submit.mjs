// Benchmark RNF06 — submit de 1500 eventos (F5.3).
//
// Mirror de `bench/submit.bench.ts` da referência: banco temporário com a
// lição benchmark + 500 sessões completas; submit frio (cálculo completo de
// métricas) medido uma vez; depois autocannon (10 conexões, 10s) martelando
// o MESMO submit — que cai no caminho idempotente do RN14 (a sessão já está
// COMPLETED), exatamente como no baseline do docs/BENCH_ENV.md.
//
// Alvo: p95 ≤ 150ms e 0 non-2xx. Sai com código 1 se a RNF não for cumprida
// (um job que não pode reprovar não é gate).

import {
  BENCH_LESSON_ID,
  buildKeystrokes,
  computeReport,
  login,
  printReferenceEnvironment,
  printReport,
  readPeakRssKb,
  runAutocannon,
  startBenchServer,
  stopBenchServer,
} from "./harness.mjs";

async function main() {
  printReferenceEnvironment();

  const server = await startBenchServer({ seedSessions: 500 });
  try {
    console.info(
      "Populando banco com 500 sessões completas do usuário de teste (SQLite em arquivo)...",
    );
    const token = await login(server.baseUrl);
    const authHeaders = { authorization: `Bearer ${token}` };
    console.info("Seed concluído.");
    console.info("");

    // Sessão do bench (nova) — o autocannon vai martelar o submit dela.
    const startResponse = await fetch(`${server.baseUrl}/sessions`, {
      method: "POST",
      headers: { "content-type": "application/json", ...authHeaders },
      body: JSON.stringify({ lessonId: BENCH_LESSON_ID }),
    });
    const started = await startResponse.json();
    if (startResponse.status !== 201) {
      throw new Error(`start de sessão falhou: ${startResponse.status} ${JSON.stringify(started)}`);
    }
    const sessionId = started.sessionId;

    // Mesma dormida da referência (activeDurationMs ≥ 3000 para WPM real).
    await new Promise((resolve) => setTimeout(resolve, 3100));

    const payload = buildKeystrokes(1500);
    const body = JSON.stringify({ keystrokes: payload });

    console.info("Submit frio (cálculo completo de métricas, 1500 eventos):");
    const coldStart = performance.now();
    const coldResponse = await fetch(`${server.baseUrl}/sessions/${sessionId}/submit`, {
      method: "POST",
      headers: { "content-type": "application/json", ...authHeaders },
      body,
    });
    const coldBody = await coldResponse.json();
    const coldLatencyMs = performance.now() - coldStart;
    console.info(`  status=${String(coldResponse.status)} latência=${coldLatencyMs.toFixed(1)}ms`);
    if (coldResponse.status !== 200) {
      throw new Error(`submit frio falhou: ${JSON.stringify(coldBody)}`);
    }
    console.info("");

    console.info("Benchmark autocannon (directo no backend, 10 conexões, 10s, 1500 eventos):");
    const { result, responseTimes } = await runAutocannon(
      `${server.baseUrl}/sessions/${sessionId}/submit`,
      authHeaders,
      body,
      { method: "POST", connections: 10, duration: 10 },
    );
    const report = computeReport(result, responseTimes);
    const rssKb = readPeakRssKb(server.child.pid);
    if (rssKb !== null) {
      console.info(`  RSS pico do servidor: ${(rssKb / 1024).toFixed(1)} MiB (VmHWM)`);
    }
    const fulfilled = printReport("", report, 150, "RNF06");

    if (!fulfilled) {
      console.error("RNF06 NÃO ATENDIDO no acesso directo ao backend");
      process.exitCode = 1;
    }
  } finally {
    await stopBenchServer(server);
  }
}

main().catch((error) => {
  console.error("[bench] Falha ao executar benchmark", error);
  process.exit(1);
});
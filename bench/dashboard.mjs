// Benchmark RNF11 — dashboard de hábitos (F5.4).
//
// Mirror de `bench/dashboard.bench.ts` da referência, COM UMA CORREÇÃO de
// dataset: o bench da referência semeia 500 sessões completas, mas o
// `GetDashboardHabits` lê só `daily_metrics_aggregate` (ADR-020 — agregação
// pré-computada) — ou seja, ele mede um dashboard de agregados VAZIOS (o
// próprio docs/BENCH_ENV.md registra RNF11 como "Pendente implementação").
// Aqui o seed são os **365 agregados diários de 1 ano** que o PRD/BENCH_ENV
// descrevem ("52 semanas = 365 DailyMetricsAggregate"), com chaves de data no
// fuso local do perfil (RN37) — o pior caso real da rota.
//
// Alvo: p95 ≤ 500ms e 0 non-2xx. Sai com código 1 se a RNF não for cumprida.

import {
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

  const server = await startBenchServer({ seedAggregates: 365 });
  try {
    console.info("Populando banco com 52 semanas (365 agregados) de dados do dashboard...");
    const token = await login(server.baseUrl);
    const authHeaders = { authorization: `Bearer ${token}` };
    console.info("Seed concluído.");
    console.info("");

    console.info("Benchmark GET /me/dashboard/habits (10 conexões, 10s, 1 ano de agregados):");
    const { result, responseTimes } = await runAutocannon(
      `${server.baseUrl}/me/dashboard/habits`,
      authHeaders,
      undefined,
      { method: "GET", connections: 10, duration: 10 },
    );
    const report = computeReport(result, responseTimes);
    const rssKb = readPeakRssKb(server.child.pid);
    if (rssKb !== null) {
      console.info(`  RSS pico do servidor: ${(rssKb / 1024).toFixed(1)} MiB (VmHWM)`);
    }
    const fulfilled = printReport("Dashboard Habits", report, 500, "RNF11");

    if (!fulfilled) {
      console.error("RNF11 NÃO ATENDIDO em /me/dashboard/habits (p95 > 500ms ou requisições falhando)");
      process.exitCode = 1;
    }
  } finally {
    await stopBenchServer(server);
  }
}

main().catch((error) => {
  console.error("[bench:dashboard] Falha ao executar benchmark", error);
  process.exit(1);
});
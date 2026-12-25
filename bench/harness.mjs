// Harness compartilhado dos benchmarks RNF06/RNF11 (F5.3/F5.4).
//
// Espelha a metodologia de `bench/benchHarness.ts` da referência: mesma
// lição benchmark, mesmos keystrokes, mesmo relatório (p95 calculado à mão
// a partir dos tempos de resposta — comparável ao baseline do
// docs/BENCH_ENV.md), mesma regra de veredito (`non2xx > 0` reprova: medir
// o quanto o servidor erra rápido não mede desempenho).
//
// O servidor benchado é o app de PRODUÇÃO (`target/release/examples/
// bench_server` — o mesmo grafo de dependências do `main.rs`), sobre um
// banco temporário semeado. A referência sobe o Nest pelo `createNestApp`;
// aqui sobe o axum pelo `create_app`.

import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import os from "node:os";
import autocannon from "autocannon";

const __dirname = dirname(fileURLToPath(import.meta.url));
export const REPO_ROOT = join(__dirname, "..");
const BENCH_BIN = join(REPO_ROOT, "target", "release", "examples", "bench_server");

export const BENCH_LESSON_ID = "10000000-0000-4000-8000-000000000001";
export const BENCH_EMAIL = "bench@email.com";
export const BENCH_PASSWORD = "senha1234";

// As 7 letras do `buildKeystrokes` da referência.
const LETTERS = ["a", "s", "d", "f", "j", "k", "l"];

/** `buildKeystrokes(count)` da referência — CORRECT ciclando as 7 letras. */
export function buildKeystrokes(count) {
  const keystrokes = [];
  for (let i = 0; i < count; i++) {
    const logical = LETTERS[i % LETTERS.length];
    keystrokes.push({
      expectedKey: logical,
      typedKey: logical,
      physicalKey: `Key${logical.toUpperCase()}`,
      logicalKey: logical,
      eventType: "CORRECT",
      timestampMs: 100 + i * 12,
      latencyMs: i % 2 === 0 ? 90 : 120,
      composedCharacter: null,
    });
  }
  return keystrokes;
}

/** Imprime o ambiente de referência (mirror de `printReferenceEnvironment`). */
export function printReferenceEnvironment() {
  const cpus = os.cpus();
  const cpuModel = (cpus[0]?.model ?? "desconhecido").trim();
  console.info("Ambiente de referência (RNF06/RNF11):");
  console.info(`  OS: ${os.platform()} ${os.release()}`);
  console.info(`  CPU: ${cpuModel} (${String(cpus.length)} núcleos lógicos)`);
  console.info(`  RAM: ${(os.totalmem() / 1024 ** 3).toFixed(1)} GiB`);
  console.info(`  Node: ${process.version}`);
  console.info("");
}

/** Garante que o binário do bench server está buildado (release). */
function ensureBenchBinary() {
  if (existsSync(BENCH_BIN)) return;
  console.info("[bench] buildando bench_server (cargo build --release)...");
  const result = spawnSync(
    "cargo",
    ["build", "--release", "-p", "server", "--example", "bench_server"],
    { cwd: REPO_ROOT, stdio: "inherit" },
  );
  if (result.status !== 0) {
    throw new Error("falha ao buildar bench_server (cargo build --release)");
  }
}

/**
 * Sobe o bench server (banco temporário semeado) e espera a linha BASE_URL.
 * O stdin fica aberto (pipe) — o server só desliga com `quit` (ou EOF).
 */
export async function startBenchServer({ seedSessions = 0, seedAggregates = 0 } = {}) {
  ensureBenchBinary();
  const tempDir = mkdtempSync(join(tmpdir(), "opentype-bench-rust-"));
  const dbPath = join(tempDir, "bench.sqlite");
  const args = ["--db", dbPath];
  if (seedSessions > 0) args.push("--seed-sessions", String(seedSessions));
  if (seedAggregates > 0) args.push("--seed-aggregates", String(seedAggregates));

  const child = spawn(BENCH_BIN, args, { stdio: ["pipe", "pipe", "pipe"] });
  let stderrTail = "";
  child.stderr.on("data", (chunk) => {
    stderrTail = (stderrTail + chunk.toString()).slice(-2000);
  });

  try {
    const baseUrl = await readBaseUrl(child, 60_000);
    return { child, baseUrl, tempDir, dbPath };
  } catch (error) {
    child.kill("SIGKILL");
    rmSync(tempDir, { recursive: true, force: true });
    throw new Error(`${error.message}\nstderr do bench_server:\n${stderrTail}`);
  }
}

/** Lê o stdout até a linha `BASE_URL=...` (ou estoura o timeout). */
function readBaseUrl(child, timeoutMs) {
  return new Promise((resolve, reject) => {
    let buffer = "";
    const timer = setTimeout(() => {
      cleanup();
      reject(new Error(`bench_server não anunciou BASE_URL em ${timeoutMs}ms`));
    }, timeoutMs);
    const onData = (chunk) => {
      buffer += chunk.toString();
      const line = buffer.split("\n").find((l) => l.startsWith("BASE_URL="));
      if (line) {
        cleanup();
        resolve(line.slice("BASE_URL=".length).trim());
      }
    };
    const onClose = (code) => {
      cleanup();
      reject(new Error(`bench_server saiu antes de anunciar BASE_URL (code ${code})`));
    };
    const onError = (error) => {
      cleanup();
      reject(error);
    };
    function cleanup() {
      clearTimeout(timer);
      child.stdout.off("data", onData);
      child.off("close", onClose);
      child.off("error", onError);
    }
    child.stdout.on("data", onData);
    child.on("close", onClose);
    child.on("error", onError);
  });
}

/** Login como o usuário bench (pré-criado no seed) → accessToken. */
export async function login(baseUrl, email = BENCH_EMAIL, password = BENCH_PASSWORD) {
  const response = await fetch(`${baseUrl}/auth/login`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ email, password }),
  });
  const body = await response.json();
  if (!response.ok || !body.accessToken) {
    throw new Error(`login falhou: ${response.status} ${JSON.stringify(body)}`);
  }
  return body.accessToken;
}

/**
 * Corre autocannon e devolve `{ result, responseTimes }`. Os tempos de
 * resposta alimentam o p95 calculado à mão (metodologia do reference).
 */
export async function runAutocannon(url, headers, body, { method = "POST", connections = 10, duration = 10 } = {}) {
  const responseTimes = [];
  const options = {
    url,
    method,
    headers: { "content-type": "application/json", ...headers },
    connections,
    duration,
  };
  if (body !== undefined) options.body = body;
  const instance = autocannon(options);
  instance.on("response", (_client, _status, _bytes, responseTime) => {
    responseTimes.push(responseTime);
  });
  const result = await instance;
  return { result, responseTimes };
}

/** Relatório no shape do `printReport` da referência (p95 à mão). */
export function computeReport(result, responseTimes) {
  const sorted = [...responseTimes].sort((a, b) => a - b);
  const p95Index = Math.min(sorted.length - 1, Math.floor(sorted.length * 0.95));
  return {
    totalRequests: sorted.length,
    non2xx: result.non2xx,
    requestsPerSecond: result.requests.average,
    throughputKibS: result.throughput.average / 1024,
    averageMs: result.latency.average,
    p50Ms: result.latency.p50,
    p90Ms: result.latency.p90,
    p95Ms: sorted[p95Index] ?? 0,
    p97_5Ms: result.latency.p97_5,
    p99Ms: result.latency.p99,
  };
}

/**
 * Imprime o relatório e devolve `true` só se a RNF foi cumprida.
 * `non2xx > 0` reprova (mirror do commentário do reference: latência de
 * erro é mais rápida que a de sucesso — medir só p95 premia a falha).
 */
export function printReport(title, report, budgetMs = 150, label = "RNF06") {
  const withinBudget = report.p95Ms <= budgetMs;
  const allSucceeded = report.non2xx === 0;
  const fulfilled = withinBudget && allSucceeded;
  if (title !== "") {
    console.info(`${title}:`);
  }
  console.info(`  requisições: ${String(report.totalRequests)} (non-2xx: ${String(report.non2xx)})`);
  console.info(`  requisições/s: ${report.requestsPerSecond.toFixed(0)}`);
  console.info(`  throughput: ${report.throughputKibS.toFixed(1)} KiB/s`);
  console.info(`  latência média: ${report.averageMs.toFixed(1)}ms`);
  console.info(`  latência p50: ${report.p50Ms.toFixed(1)}ms`);
  console.info(`  latência p90: ${report.p90Ms.toFixed(1)}ms`);
  console.info(`  latência p95 (calculado): ${report.p95Ms.toFixed(1)}ms`);
  console.info(`  latência p97.5: ${report.p97_5Ms.toFixed(1)}ms`);
  console.info(`  latência p99: ${report.p99Ms.toFixed(1)}ms`);
  if (!allSucceeded) {
    const errorShare = (report.non2xx / report.totalRequests) * 100;
    console.info(
      `  ATENÇÃO: ${String(report.non2xx)} de ${String(report.totalRequests)} requisições ` +
        `(${errorShare.toFixed(1)}%) falharam — a latência acima é a de um servidor ` +
        `que está errando, não a de um que está atendendo.`,
    );
  }
  const verdict = fulfilled
    ? "ATENDIDO"
    : allSucceeded
      ? "NÃO ATENDIDO (latência acima do orçamento)"
      : "NÃO ATENDIDO (requisições falhando — latência não é comparável)";
  console.info(`${label} (p95 ≤ ${String(budgetMs)}ms, 0 non-2xx): ${verdict}`);
  return fulfilled;
}

/** RSS pico (VmHWM) do processo do servidor, em KiB — `null` se indisponível. */
export function readPeakRssKb(pid) {
  try {
    const status = readFileSync(`/proc/${pid}/status`, "utf8");
    const match = status.match(/VmHWM:\s+(\d+)\s+kB/);
    return match ? Number(match[1]) : null;
  } catch {
    return null;
  }
}

/** Manda `quit`, espera o processo sair (mata se pendurar) e limpa o temp. */
export async function stopBenchServer({ child, tempDir }) {
  if (child.exitCode === null && child.signalCode === null) {
    child.stdin.write("quit\n");
    child.stdin.end();
    await new Promise((resolve) => {
      const timer = setTimeout(resolve, 5000);
      child.once("close", () => {
        clearTimeout(timer);
        resolve();
      });
    });
    if (child.exitCode === null && child.signalCode === null) {
      child.kill("SIGKILL");
    }
  }
  rmSync(tempDir, { recursive: true, force: true });
}
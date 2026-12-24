#!/usr/bin/env python3
"""Harness A/B de paridade de contrato (F5.2 — ADR-028 item 3).

Dispara a MESMA sequência de requisições contra a API de referência
(NestJS/TypeScript, executada a partir do código-fonte da pasta de
referência) e contra a API Rust (binário release deste workspace), compara
as respostas JSON parseadas e reporta divergências.

## Por que tsx a partir do fonte (e não `dist/`)

O `dist/` commitado na referência (2026-09-21) é ANTERIOR ao refactor do
ADR-024 (composition root único + remoção da pilha Express) e ao
`d989c8a` (admin_settings no motor de pacing) — medir contra ele seria
medir outro app. O harness roda o código-fonte atual via `tsx` (o mesmo
runner do `npm run dev` da referência), sem escrever nada na pasta de
referência.

## Por que Node 24 (e não o default do sistema)

O `better-sqlite3` instalado em `node_modules` foi compilado para
NODE_MODULE_VERSION 137 (ABI do Node 24). O Node default da máquina (22)
e até o Node 25 (ABI 141, citado no BENCH_ENV.md — desatualizado quanto a
isso) falham com `ERR_DLOPEN_FAILED`. O harness prepende
`~/.nvm/versions/node/v24.21.0/bin` ao PATH do processo da referência
(override: `--node-bin`).

## Bancos (D1/D2 aprovados)

- A referência roda contra uma CÓPIA do `data/opentype.sqlite` dela (o
  original nunca é tocado — D1); a cópia inclui `-wal`/`-shm` se existirem.
- A API Rust roda contra um banco temporário novo (migração + seed de
  107 lições — os mesmos IDs do dump da referência, logo `/lessons` é
  comparável estrito).
- Cada run sobe processos novos: o rate limiter (em memória, por app) e
  os usuários de teste não vazam entre runs.

## Tolerâncias (não-determinismo aceitável)

- Tokens (`accessToken`, `refreshToken`, `devToken`), UUIDs de run
  (usuário/sessão) e timestamps (`createdAt`, `lastPracticedAt`, …) são
  normalizados por rota — regras explícitas em `NORMALIZATION`.
- `activeDurationMs`/`grossWpm`/`netWpm` do submit dependem do relógio
  entre start e submit — normalizados (a referência também não os garante
  iguais entre runs; o e2e dela só afirma `>= 3000`). Mesma classe:
  `practice-status.accumulatedActiveMs`/`breakRemainingMs`,
  `key-performance.[].recencyScore`/`weakKeyScore` (tempo decorrido desde
  a última prática — a fórmula é idêntica nos dois lados, travada pelos
  testes F2 com clock injetado) e `dashboard-habits` `kpis.netWpm`/
  `trend[].netWpm` (derivam da duração ativa real). `accuracy` e latências
  médias são determinísticos e permanecem de comparação estrita.
- `/me/reinforcement-lesson`: comparado ÀS CELAS (estrutura + invariantes)
  — com < 10 padrões o fallback de combinações usa `Math.random` na
  referência e LCG no port (F5.2: diff cego quando o fallback dispara;
  com um usuário novo é sempre o caso).
- Verificações INTERNAS de cada lado (RN14 re-submit idêntico, códigos de
  erro esperados, invariantes do reforço) rodam em cada lado isoladamente
  e entram no relatório como `INTERNAL`.

## Uso

    python3 scripts/ab_parity.py                 # referência + Rust
    python3 scripts/ab_parity.py --rust-only     # só Rust (consistência interna)
    python3 scripts/ab_parity.py --verbose       # dumps de divergência
    python3 scripts/ab_parity.py --keep          # mantém bancos temporários

Exit code: 0 = paridade total; 1 = divergência ou falha de infraestrutura.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import socket
import sqlite3
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

# Segredo de teste do harness — NÃO é segredo real (valor público no
# script); nenhum token/senha de run é impresso no relatório.
JWT_SECRET = "ab-parity-test-secret"
PASSWORD = "senha-paridade-123"
NEW_PASSWORD = "senha-trocada-456"

DEFAULT_REF_DIR = "/run/media/dalmo/Dados-Externo/Documentos/Projetos/Open-type-tutor-py"
DEFAULT_NODE_BIN = str(Path.home() / ".nvm/versions/node/v24.21.0/bin")
DEFAULT_RUST_BIN = "target/release/server"

REF_DIR = Path(DEFAULT_REF_DIR)
RUN_ID = time.strftime("%H%M%S")

# ---------------------------------------------------------------------------
# HTTP mínimo (stdlib)
# ---------------------------------------------------------------------------


class HttpError(Exception):
    """Resposta não-JSON ou falha de transporte (infra, não paridade)."""


class Side:
    """Um dos lados do par (referência ou Rust) + estado do run."""

    def __init__(self, name: str, base_url: str, db_path: Path | None = None):
        self.name = name
        self.base_url = base_url.rstrip("/")
        self.db_path = db_path

    def http(
        self,
        method: str,
        path: str,
        token: str | None = None,
        body: object | None = None,
    ) -> tuple[int, object]:
        url = f"{self.base_url}{path}"
        data = None
        headers = {"content-type": "application/json"}
        if token is not None:
            headers["authorization"] = f"Bearer {token}"
        if body is not None:
            data = json.dumps(body).encode("utf-8")
        request = urllib.request.Request(url, data=data, headers=headers, method=method)
        try:
            with urllib.request.urlopen(request, timeout=30) as response:
                raw = response.read()
                status = response.status
        except urllib.error.HTTPError as error:  # 4xx/5xx também são resposta
            raw = error.read()
            status = error.code
        try:
            return status, json.loads(raw.decode("utf-8")) if raw else None
        except (json.JSONDecodeError, UnicodeDecodeError) as exc:
            raise HttpError(f"{self.name} {method} {path}: corpo não-JSON: {exc}") from exc

    def promote_admin(self, email: str) -> None:
        """`UPDATE users SET role='admin'` no banco deste lado (o papel viaja
        no JWT — a promoção precisa vir antes do login admin)."""
        if self.db_path is None:
            raise HttpError(f"{self.name}: sem banco para promover admin")
        connection = sqlite3.connect(self.db_path)
        try:
            connection.execute(
                "UPDATE users SET role = 'admin' WHERE email = ?", (email,)
            )
            connection.commit()
        finally:
            connection.close()


# ---------------------------------------------------------------------------
# Normalização + comparação
# ---------------------------------------------------------------------------

NORM = "<NORM>"

# Regras por chave de passo: caminhos JSON (relativos ao corpo) substituídos
# por um placeholder. Lições/Settings SEMEDAS têm IDs iguais nos dois lados
# e NÃO são normalizadas — divergência nelas é paridade real.
NORMALIZATION: dict[str, list[str]] = {
    "health": ["timestamp"],
    "register": ["userId"],
    "register-user2": ["userId"],
    "login": ["accessToken", "refreshToken"],
    "login-user2": ["accessToken", "refreshToken"],
    "login-new-password": ["accessToken", "refreshToken"],
    "login-admin": ["accessToken", "refreshToken"],
    "refresh": ["accessToken", "refreshToken"],
    "me": ["id", "createdAt"],
    "me-refreshed": ["id", "createdAt"],
    "patch-layout": ["userId"],
    "patch-layout-revert": ["userId"],
    "session-start": ["sessionId"],
    "session-pause": ["sessionId"],
    "session-resume": ["sessionId"],
    "submit": ["sessionId", "metrics.activeDurationMs", "metrics.grossWpm", "metrics.netWpm"],
    "submit-again": ["sessionId", "metrics.activeDurationMs", "metrics.grossWpm", "metrics.netWpm"],
    "progress": ["lastCompletedAt"],
    # recencyScore/weakKeyScore dependem do tempo decorrido entre o submit e
    # a leitura (a fórmula é idêntica nos dois lados — travada pelos testes
    # de unidade F2 com clock injetado; o que difere é o `now` real).
    "key-performance": [
        "[].id",
        "[].userId",
        "[].lastPracticedAt",
        "[].recencyScore",
        "[].weakKeyScore",
    ],
    # accumulatedActiveMs/breakRemainingMs derivam da duração real da sessão.
    "practice-status": ["accumulatedActiveMs", "breakRemainingMs"],
    # netWpm do dashboard deriva da duração ativa real (totalActiveMs).
    "dashboard-habits": ["kpis.netWpm", "trend[].netWpm"],
    "pedagogical-lesson": ["progressCard.id", "progressCard.userId", "progressCard.date"],
    "forgot-password": ["devToken"],
}

# Passos comparados às cegas (fallback não-determinístico do reforço).
BLIND_STEPS = {"reinforcement"}


def normalize_paths(value: object, paths: list[str]) -> object:
    """Aplica caminhos `a.b[].c` sobre um corpo JSON (cópia)."""
    for path in paths:
        segments = [seg for seg in path.replace("[", ".[").split(".") if seg]
        _set_at(value, segments, NORM)
    return value


def _set_at(value: object, segments: list[str], replacement: object) -> None:
    if not segments:
        return
    segment = segments[0]
    if segment == "":
        # caminho começava com "." vazio — ignora
        segments = segments[1:]
        if not segments:
            return
        segment = segments[0]
    if segment.endswith("]"):
        # bloco de array: "field[]" ou "[]"
        field = segment[: segment.index("[")]
        if field:
            child = value.get(field) if isinstance(value, dict) else None
            if isinstance(child, list):
                for item in child:
                    _set_at(item, segments[1:], replacement)
            return
        # "[]": aplica em todos os itens da lista raiz
        if isinstance(value, list):
            for item in value:
                _set_at(item, segments[1:], replacement)
        return
    if isinstance(value, dict) and segment in value:
        if len(segments) == 1:
            value[segment] = replacement
        else:
            _set_at(value[segment], segments[1:], replacement)


def structurally_equal(a: object, b: object) -> bool:
    """Igualdade estrutural (chaves/tipos/tamanhos — valores livres)."""
    if isinstance(a, dict) and isinstance(b, dict):
        return set(a.keys()) == set(b.keys()) and all(
            structurally_equal(a[key], b[key]) for key in a
        )
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(
            structurally_equal(x, y) for x, y in zip(a, b)
        )
    if isinstance(a, bool) or isinstance(b, bool):
        return isinstance(a, bool) and isinstance(b, bool) and a == b
    return type(a) is type(b)


def diff_lines(a: object, b: object, prefix: str = "") -> list[str]:
    """Diff recursivo legível (repr truncado) para o relatório."""
    out: list[str] = []
    if isinstance(a, dict) and isinstance(b, dict):
        for key in sorted(set(a) | set(b)):
            path = f"{prefix}.{key}" if prefix else key
            if key not in a:
                out.append(f"{path}: ausente em REF, presente em RUST={_brief(b[key])}")
            elif key not in b:
                out.append(f"{path}: presente em REF={_brief(a[key])}, ausente em RUST")
            else:
                out.extend(diff_lines(a[key], b[key], path))
    elif isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            out.append(f"{prefix}: tamanho REF={len(a)} RUST={len(b)}")
        for index, (x, y) in enumerate(zip(a, b)):
            out.extend(diff_lines(x, y, f"{prefix}[{index}]"))
    elif a != b or type(a) is not type(b):
        out.append(f"{prefix}: REF={_brief(a)} RUST={_brief(b)}")
    return out


def _brief(value: object, limit: int = 90) -> str:
    text = json.dumps(value, ensure_ascii=False, sort_keys=True)
    return text if len(text) <= limit else text[: limit - 3] + "..."


# ---------------------------------------------------------------------------
# Fluxo idêntico nos dois lados
# ---------------------------------------------------------------------------

KEYSTROKES = [
    {"expectedKey": "a", "physicalKey": "KeyA", "logicalKey": "a", "eventType": "CORRECT", "timestampMs": 100, "latencyMs": 120},
    {"expectedKey": "s", "physicalKey": "KeyS", "logicalKey": "s", "eventType": "CORRECT", "timestampMs": 250, "latencyMs": 110},
    {"expectedKey": "d", "typedKey": "f", "physicalKey": "KeyD", "logicalKey": "d", "eventType": "INCORRECT", "timestampMs": 400, "latencyMs": 140},
    {"expectedKey": "d", "physicalKey": "KeyD", "logicalKey": "d", "eventType": "CORRECTION", "timestampMs": 550},
    {"expectedKey": "f", "physicalKey": "KeyF", "logicalKey": "f", "eventType": "CORRECT", "timestampMs": 700, "latencyMs": 130},
    {"expectedKey": "g", "physicalKey": "KeyG", "logicalKey": "g", "eventType": "CORRECT", "timestampMs": 850, "latencyMs": 120},
    {"expectedKey": "h", "physicalKey": "KeyH", "logicalKey": "h", "eventType": "CORRECT", "timestampMs": 1000, "latencyMs": 125},
]


class Flow:
    """Executa a sequência e grava (chave, status, corpo) por passo."""

    def __init__(self, side: Side):
        self.side = side
        self.results: dict[str, tuple[int, object]] = {}
        self.internal: list[str] = []  # verificações dentro de um lado

    def call(
        self,
        key: str,
        method: str,
        path: str,
        token: str | None = None,
        body: object | None = None,
    ) -> tuple[int, object]:
        status, payload = self.side.http(method, path, token=token, body=body)
        self.results[key] = (status, payload)
        return status, payload

    def expect_error(self, key: str, status: int, code: str) -> None:
        """Verificação interna: status + `error.code` esperados."""
        actual_status, payload = self.results[key]
        if actual_status != status:
            self.internal.append(f"{key}: status {actual_status} ≠ {status}")
            return
        actual_code = (payload or {}).get("error", {}).get("code") if isinstance(payload, dict) else None
        if actual_code != code:
            self.internal.append(f"{key}: code {actual_code} ≠ {code}")

    def run(self) -> None:
        side = self.side
        # Mesmo email nos dois lados: servidores/bancos separados (sem
        # colisão) e o campo `email` de /users/me passa a ser comparável.
        email = f"ab-{RUN_ID}@parity.test"
        email2 = f"ab2-{RUN_ID}@parity.test"

        # --- saúde + registro ---
        self.call("health", "GET", "/health")
        status, payload = self.call(
            "register",
            "POST",
            "/auth/register",
            body={"name": "Paridade", "email": email, "password": PASSWORD},
        )
        if status != 201 or not isinstance(payload, dict) or "userId" not in payload:
            raise HttpError(f"{side.name}: registro falhou ({status})")
        self.call(
            "register-duplicate",
            "POST",
            "/auth/register",
            body={"name": "Paridade", "email": email, "password": PASSWORD},
        )
        self.expect_error("register-duplicate", 409, "USER_ALREADY_EXISTS")

        # --- login ---
        status, payload = self.call(
            "login", "POST", "/auth/login", body={"email": email, "password": PASSWORD}
        )
        if status != 200:
            raise HttpError(f"{side.name}: login falhou ({status})")
        access = payload["accessToken"]
        refresh = payload["refreshToken"]
        self.call(
            "login-wrong",
            "POST",
            "/auth/login",
            body={"email": email, "password": "senha-errada-1"},
        )
        self.expect_error("login-wrong", 401, "INVALID_CREDENTIALS")

        # --- perfil ---
        self.call("me", "GET", "/users/me", token=access)
        self.call("patch-layout", "PATCH", "/users/me", token=access, body={"layout": "US-INTERNATIONAL"})
        self.call("patch-layout-revert", "PATCH", "/users/me", token=access, body={"layout": "ABNT2"})

        # --- lições (seeds idênticos nos dois lados — comparação estrita) ---
        status, payload = self.call("lessons", "GET", "/lessons?level=1", token=access)
        if status != 200 or not isinstance(payload, list) or not payload:
            raise HttpError(f"{side.name}: lista de lições vazia/falhou ({status})")
        lesson_id = payload[0]["id"]
        self.call("lesson", "GET", f"/lessons/{lesson_id}", token=access)

        # --- sessão: start → pause → resume → submit (RN14) ---
        status, payload = self.call(
            "session-start", "POST", "/sessions", token=access, body={"lessonId": lesson_id}
        )
        if status != 201:
            raise HttpError(f"{side.name}: start de sessão falhou ({status})")
        session_id = payload["sessionId"]
        if payload.get("state") != "RUNNING":
            self.internal.append(f"session-start: state {payload.get('state')} ≠ RUNNING")
        self.call("session-pause", "POST", f"/sessions/{session_id}/pause", token=access)
        self.call("session-resume", "POST", f"/sessions/{session_id}/resume", token=access)

        # Mesma dormida nos dois lados (activeDurationMs ≥ 3000, como o e2e).
        time.sleep(3.1)

        status, first_submit = self.call(
            "submit",
            "POST",
            f"/sessions/{session_id}/submit",
            token=access,
            body={"keystrokes": KEYSTROKES},
        )
        if status != 200:
            raise HttpError(f"{side.name}: submit falhou ({status})")
        self.call(
            "submit-again",
            "POST",
            f"/sessions/{session_id}/submit",
            token=access,
            body={"keystrokes": KEYSTROKES},
        )
        # RN14: re-submit idêntico DENTRO do lado (corpo igual, sem normalizar).
        if self.results["submit-again"][1] != first_submit:
            self.internal.append("submit-again: RN14 violada — corpo diferente do primeiro submit")

        # --- progresso / reforço / métricas ---
        self.call("progress", "GET", "/me/progress", token=access)
        self.call("reinforcement", "GET", "/me/reinforcement-lesson", token=access)
        status, payload = self.results["reinforcement"]
        if status == 200 and isinstance(payload, dict):
            if payload.get("type") != "REINFORCEMENT" or payload.get("difficulty") != "REINFORCEMENT":
                self.internal.append("reinforcement: type/difficulty ≠ REINFORCEMENT")
            if not payload.get("targetKeys"):
                self.internal.append("reinforcement: targetKeys vazio")
        self.call("key-performance", "GET", "/me/key-performance", token=access)
        self.call("practice-status", "GET", "/me/practice-status", token=access)
        self.call("lesson-pacing", "GET", "/me/lesson-pacing", token=access)
        self.call("lessons-performance", "GET", "/me/lessons/performance", token=access)
        self.call(
            "pedagogical-lesson",
            "GET",
            "/me/pedagogical-lesson?confirmsNoLookingAtKeyboard=true",
            token=access,
        )

        # --- dashboard (usuário novo: agregados vazios nos dois lados) ---
        self.call("dashboard-habits", "GET", "/me/dashboard/habits", token=access)
        self.call("dashboard-mastery", "GET", "/me/dashboard/mastery", token=access)
        self.call("dashboard-proximity", "GET", "/me/dashboard/proximity", token=access)

        # --- ergonômico ---
        self.call(
            "ergonomic-check",
            "POST",
            "/me/ergonomic-check",
            token=access,
            body={
                "seatHeightOk": True,
                "lumbarSupportOk": True,
                "monitorAtEyeLevel": True,
                "wristSupportOk": True,
                "discomfortReported": False,
            },
        )

        # --- RNF08: refresh rotaciona; o token novo autentica ---
        status, payload = self.call(
            "refresh", "POST", "/auth/refresh", body={"refreshToken": refresh}
        )
        if status != 200:
            raise HttpError(f"{side.name}: refresh falhou ({status})")
        access2 = payload["accessToken"]
        self.call("me-refreshed", "GET", "/users/me", token=access2)

        # --- recuperação de senha (devToken nos dois lados — modo dev) ---
        status, payload = self.call(
            "forgot-password", "POST", "/auth/forgot-password", body={"email": email}
        )
        if status != 200:
            raise HttpError(f"{side.name}: forgot-password falhou ({status})")
        dev_token = payload.get("devToken") if isinstance(payload, dict) else None
        if dev_token:
            self.call(
                "reset-password",
                "POST",
                "/auth/reset-password",
                body={"token": dev_token, "newPassword": NEW_PASSWORD},
            )
            self.call(
                "login-new-password",
                "POST",
                "/auth/login",
                body={"email": email, "password": NEW_PASSWORD},
            )
        else:
            self.internal.append("forgot-password: devToken ausente (modo dev esperado)")

        # --- segundo usuário: RN17 + 403 admin ---
        self.call(
            "register-user2",
            "POST",
            "/auth/register",
            body={"name": "Intruso", "email": email2, "password": PASSWORD},
        )
        status, payload = self.call(
            "login-user2", "POST", "/auth/login", body={"email": email2, "password": PASSWORD}
        )
        if status != 200:
            raise HttpError(f"{side.name}: login user2 falhou ({status})")
        token2 = payload["accessToken"]
        self.call("admin-forbidden", "GET", "/admin/settings", token=token2)
        self.expect_error("admin-forbidden", 403, "FORBIDDEN")
        self.call(
            "submit-alien",
            "POST",
            f"/sessions/{session_id}/submit",
            token=token2,
            body={"keystrokes": KEYSTROKES},
        )
        self.expect_error("submit-alien", 403, "SESSION_NOT_OWNED")

        # --- admin: promoção via SQL + fluxo de settings ---
        # A senha do usuário 1 foi trocada no reset acima (quando devToken
        # existe); o login admin usa a senha vigente.
        current_password = NEW_PASSWORD if dev_token else PASSWORD
        side.promote_admin(email)
        self.call(
            "login-admin",
            "POST",
            "/auth/login",
            body={"email": email, "password": current_password},
        )
        status, payload = self.results["login-admin"]
        if status != 200:
            raise HttpError(f"{side.name}: login admin falhou ({status})")
        admin_token = payload["accessToken"]
        self.call("admin-settings-get", "GET", "/admin/settings", token=admin_token)
        self.call(
            "admin-settings-patch",
            "PATCH",
            "/admin/settings",
            token=admin_token,
            body={"macroLessonsThreshold": 9},
        )
        self.call("admin-settings-reread", "GET", "/admin/settings", token=admin_token)
        self.call(
            "admin-settings-invalid",
            "PATCH",
            "/admin/settings",
            token=admin_token,
            body={"macroLessonsThreshold": -1},
        )
        self.expect_error("admin-settings-invalid", 422, "VALIDATION_ERROR")

        # --- guards anônimos ---
        self.call("me-anonymous", "GET", "/users/me")
        self.expect_error("me-anonymous", 401, "UNAUTHORIZED")
        self.call("me-bad-token", "GET", "/users/me", token="token-invalido")
        self.expect_error("me-bad-token", 401, "INVALID_TOKEN")


# ---------------------------------------------------------------------------
# Comparação entre lados
# ---------------------------------------------------------------------------


def compare_flows(ref: Flow, rust: Flow) -> tuple[list[tuple[str, str, str]], bool]:
    """Retorna (linhas do relatório, tudo_ok)."""
    rows: list[tuple[str, str, str]] = []
    all_ok = True

    keys = list(ref.results.keys())
    for key in keys:
        ref_status, ref_body = ref.results[key]
        if key not in rust.results:
            rows.append((key, "DIVERGENCE", "passo ausente no lado Rust"))
            all_ok = False
            continue
        rust_status, rust_body = rust.results[key]

        if ref_status != rust_status:
            rows.append((key, "DIVERGENCE", f"status REF={ref_status} RUST={rust_status}"))
            all_ok = False
            continue

        if key in BLIND_STEPS:
            if structurally_equal(ref_body, rust_body):
                rows.append((key, "PARITY", "estrutura idêntica (fallback tolerado)"))
            else:
                rows.append((key, "DIVERGENCE", "estrutura divergiu (mesmo com fallback)"))
                all_ok = False
            continue

        normalized_ref = normalize_paths(json.loads(json.dumps(ref_body)), NORMALIZATION.get(key, []))
        normalized_rust = normalize_paths(json.loads(json.dumps(rust_body)), NORMALIZATION.get(key, []))
        if normalized_ref == normalized_rust:
            rows.append((key, "PARITY", ""))
        else:
            lines = diff_lines(normalized_ref, normalized_rust)
            rows.append((key, "DIVERGENCE", "; ".join(lines[:6])))
            all_ok = False

    return rows, all_ok


# ---------------------------------------------------------------------------
# Infraestrutura: subir/derrubar os dois lados
# ---------------------------------------------------------------------------


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def wait_health(base_url: str, timeout_s: float, label: str) -> None:
    deadline = time.time() + timeout_s
    last_error = "sem resposta"
    while time.time() < deadline:
        try:
            with urllib.request.urlopen(f"{base_url}/health", timeout=2) as response:
                if response.status == 200:
                    return
        except Exception as error:  # noqa: BLE001 — polling de boot
            last_error = str(error)
        time.sleep(0.5)
    raise HttpError(f"{label}: /health não respondeu em {timeout_s}s ({last_error})")


def start_reference(ref_dir: Path, node_bin: str, db_path: Path, port: int, log: Path) -> subprocess.Popen:
    env = os.environ.copy()
    env["PATH"] = f"{node_bin}:{env['PATH']}"
    env["DB_PATH"] = str(db_path)
    env["PORT"] = str(port)
    env["JWT_SECRET"] = JWT_SECRET
    tsx = ref_dir / "node_modules" / ".bin" / "tsx"
    if not tsx.exists():
        raise HttpError(f"tsx não encontrado em {tsx} (npm ci na referência?)")
    return subprocess.Popen(
        [str(tsx), "src/main-nest.ts"],
        cwd=ref_dir,
        env=env,
        stdout=log.open("wb"),
        stderr=subprocess.STDOUT,
    )


def start_rust(rust_bin: Path, db_path: Path, port: int, log: Path) -> subprocess.Popen:
    env = os.environ.copy()
    env["DB_PATH"] = str(db_path)
    env["PORT"] = str(port)
    env["JWT_SECRET"] = JWT_SECRET
    return subprocess.Popen(
        [str(rust_bin)],
        env=env,
        stdout=log.open("wb"),
        stderr=subprocess.STDOUT,
    )


def stop(process: subprocess.Popen | None) -> None:
    if process is None or process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=10)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=5)


def copy_reference_db(ref_dir: Path, temp_dir: Path) -> Path:
    """Copia o banco da referência (D1: o original nunca é tocado), incluindo
    `-wal`/`-shm` se existirem (dados commitados no WAL não se perdem)."""
    source = ref_dir / "data" / "opentype.sqlite"
    if not source.exists():
        raise HttpError(f"banco da referência não encontrado: {source}")
    target = temp_dir / "ref-opentype.sqlite"
    shutil.copy2(source, target)
    for suffix in ("-wal", "-shm"):
        extra = Path(str(source) + suffix)
        if extra.exists():
            shutil.copy2(extra, Path(str(target) + suffix))
    return target


# ---------------------------------------------------------------------------
# main
# ---------------------------------------------------------------------------


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--ref-dir", default=DEFAULT_REF_DIR, help="pasta da referência (somente leitura)")
    parser.add_argument("--node-bin", default=DEFAULT_NODE_BIN, help="bin-dir do Node compatível com o better-sqlite3 instalado (ABI 137 = Node 24)")
    parser.add_argument("--rust-bin", default=DEFAULT_RUST_BIN, help="binário release da API Rust")
    parser.add_argument("--rust-only", action="store_true", help="não sobe a referência; valida só a consistência interna do lado Rust")
    parser.add_argument("--keep", action="store_true", help="mantém bancos/logs temporários")
    parser.add_argument("--verbose", action="store_true", help="imprime corpos nas divergências")
    args = parser.parse_args()

    ref_dir = Path(args.ref_dir).resolve()
    rust_bin = Path(args.rust_bin)
    if not rust_bin.exists():
        print(f"[ab] binário Rust não encontrado: {rust_bin} (cargo build --release)", file=sys.stderr)
        return 1

    temp_dir = Path(tempfile.mkdtemp(prefix="opentype-ab-"))
    ref_process = None
    rust_process = None
    exit_code = 1
    try:
        ref_port = free_port()
        rust_port = free_port()

        rust_db = temp_dir / "rust-opentype.sqlite"
        rust_db.touch()  # o `open()` do Rust migra+semeia arquivos existentes
        rust_process = start_rust(rust_bin, rust_db, rust_port, temp_dir / "rust.log")
        rust_base = f"http://127.0.0.1:{rust_port}"
        wait_health(rust_base, 15, "Rust")
        print(f"[ab] Rust ok em {rust_base} (banco {rust_db})")

        flows: dict[str, Flow] = {}
        rust_flow = Flow(Side("rust", rust_base, rust_db))
        rust_flow.run()
        flows["rust"] = rust_flow

        if not args.rust_only:
            ref_db = copy_reference_db(ref_dir, temp_dir)
            ref_process = start_reference(ref_dir, args.node_bin, ref_db, ref_port, temp_dir / "ref.log")
            ref_base = f"http://127.0.0.1:{ref_port}"
            wait_health(ref_base, 45, "referência")
            print(f"[ab] referência ok em {ref_base} (cópia do banco em {ref_db})")
            ref_flow = Flow(Side("ref", ref_base, ref_db))
            ref_flow.run()
            flows["ref"] = ref_flow

        # --- relatório ---
        print()
        if args.rust_only:
            print("== modo --rust-only: verificações internas do lado Rust ==")
            problems = flows["rust"].internal
            for problem in problems:
                print(f"  ✗ INTERNAL {problem}")
            for key, (status, _payload) in flows["rust"].results.items():
                marker = "✓" if 200 <= status < 300 or key in ERROR_KEYS else "✗"
                print(f"  {marker} {key}: {status}")
            exit_code = 0 if not problems else 1
            print(f"\n[ab] {'CONSISTENTE' if not problems else 'INTERNAS DIVERGENTES'}")
        else:
            rows, all_ok = compare_flows(flows["ref"], flows["rust"])
            print("== paridade A/B (referência × Rust) ==")
            for key, verdict, detail in rows:
                symbol = {"PARITY": "✓", "DIVERGENCE": "✗"}[verdict]
                line = f"  {symbol} {key}: {verdict}"
                if detail:
                    line += f" — {detail}"
                print(line)
            for side_name, flow in flows.items():
                for problem in flow.internal:
                    print(f"  ✗ INTERNAL [{side_name}] {problem}")
                    all_ok = False
            divergences = sum(1 for _, verdict, _ in rows if verdict != "PARITY")
            print(f"\n[ab] {len(rows)} passos comparados, {divergences} divergência(s)")
            print(f"[ab] {'PARIDADE TOTAL' if all_ok else 'DIVERGÊNCIAS ENCONTRADAS'}")
            exit_code = 0 if all_ok else 1

        if args.verbose:
            for side_name, flow in flows.items():
                print(f"\n== corpos [{side_name}] ==")
                for key, (status, payload) in flow.results.items():
                    print(f"--- {key} ({status})\n{_brief(payload, 400)}")
    except HttpError as error:
        print(f"[ab] falha de infraestrutura: {error}", file=sys.stderr)
        for name in ("ref", "rust"):
            log = temp_dir / f"{name}.log"
            if log.exists():
                tail = log.read_text(errors="replace").splitlines()[-5:]
                print(f"[ab] tail {name}.log:", file=sys.stderr)
                for line in tail:
                    print(f"    {line}", file=sys.stderr)
        exit_code = 1
    finally:
        stop(ref_process)
        stop(rust_process)
        if args.keep:
            print(f"[ab] temporários mantidos em {temp_dir}")
        else:
            shutil.rmtree(temp_dir, ignore_errors=True)
    return exit_code


# Passos cujo status esperado NÃO é 2xx (erros de contrato esperados) —
# usados só no modo --rust-only para marcar ✓/✗.
ERROR_KEYS = {
    "register-duplicate",
    "login-wrong",
    "admin-forbidden",
    "submit-alien",
    "admin-settings-invalid",
    "me-anonymous",
    "me-bad-token",
}


if __name__ == "__main__":
    sys.exit(main())
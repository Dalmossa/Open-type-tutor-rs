# Web smoke — integração web × API Rust (F6)

Verifica o **cutover**: o app web existente (Next.js, no repositório de
referência — *read-only*) falando com a **API Rust** deste repo, em vez da API
de referência. Dois níveis complementares:

| Script | O que verifica | Deps |
|---|---|---|
| `api-flows.mjs` | **Contrato de rede** dos fluxos de `docs/UI-UX-SRD.md` (§5 auth, §6 área do aluno): status + shape + códigos de erro. Roda **direto** na API e, com `--proxy`, pelo `/api/*` do web (o caminho que o navegador usa no modo padrão). | nenhuma (fetch do Node) |
| `browser-smoke.mjs` | **Zero console/network errors no web app**: dirige o web real em Chrome headless (registro via server action → cookies httpOnly → navegação pela área do aluno), capturando `console.error`, `pageerror`, `requestfailed` e respostas ≥ 400. | `puppeteer-core` (Chrome do sistema) |

## Pré-requisitos

1. **API Rust no ar** em `http://localhost:3000` (ou `--api`):
   ```bash
   JWT_SECRET="$(openssl rand -hex 32)" \
   DB_PATH=/tmp/opentype-f6.sqlite \
   PORT=3000 \
   CORS_ORIGINS="http://localhost:3002,http://127.0.0.1:3002" \
   ./target/release/server
   ```
   `JWT_SECRET` só por ambiente (nunca em argv/log/commit). `DB_PATH` temporário
   (dados de smoke, não o banco real — D1).
2. **Web no ar** apontando para a API (`BACKEND_URL=http://localhost:3000`):
   ```bash
   cd <ref>/web && BACKEND_URL=http://localhost:3000 npx next dev -p 3002
   ```
   O default do web já é `http://localhost:3000` (`.env.example` +
   `next.config.ts`), então apontar para a Rust é só subi-la na 3000.
3. **Chrome** em `/usr/bin/google-chrome` (ou `CHROME_PATH`). O
   `puppeteer-core` usa o Chrome do sistema — não baixa Chromium.

## Rodar

```bash
cd scripts/web-smoke
npm install                      # puppeteer-core (dev)

node api-flows.mjs --proxy http://localhost:3002/api   # contrato (direto + proxy)
node browser-smoke.mjs                                   # browser (console/network)
```

Exit code 0 = ok; 1 = qualquer divergência/erro real.

## ⚠️ Rate limiter de login (10 / 15 min / IP)

A API tem rate limit de **login** (10 tentativas / 15 min / IP — paridade
F4/ADR-028) e de **refresh** (30 / 15 min). O `registerAction` do web faz
register **+ login**, e o `api-flows.mjs` dispara vários logins (direto +
proxy). Rodar os smokes repetidamente **contra a mesma instância da API**
exaure o orçamento de login e o registro do browser passa a devolver
`429 TOO_MANY_REQUESTS` (sem redirect → timeout).

**Mitigação:** reinicie a API entre execuções (o rate limiter é em memória,
por processo — reiniciar zera) ou aguarde a janela de 15 min. O smoke assume
uma API **fresca**. Isso não é bug de integração: é o rate limiter funcionando
como projeto — em uso normal um usuário faz ~1 login.

## Achados do cutover (registrados no TASK_PROGRESS-RS.md)

- **`/app/session` não existe no web** — a UI-UX-SRD (§3.2) lista a rota, mas
  o web implementa a tela de digitação **dentro de `/app/lessons`**
  (`TypingInterface` + `useTypingSession`). O smoke navega pelas rotas que o
  web realmente tem.
- **Favicon ausente** — o web não versiona `favicon.ico`; o browser o pede e
  recebe 404 em todo load. Ruído pré-existente (cosmético), filtrado do
  veredito — não é erro de contrato nem da API Rust.
- **Server actions em `/app/*`** — o web faz POSTs de server action (sessão /
  refresh) nas rotas da área do aluno; funcionam (200). Um `ERR_ABORTED`
  isolado é cancelamento de navegação do próprio smoke (benigno).
- **Auth httpOnly** — tokens vivem em cookies httpOnly (`ott_access` /
  `ott_refresh`) setados por server action; o JS do browser não os lê. O
  smoke autentica pelo fluxo real de registro (não injetando cookie).
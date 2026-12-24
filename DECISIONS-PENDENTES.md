# DECISIONS-PENDENTES — decisões que dependem do usuário

Criado em 2026-12-24 (noite autônoma). Itens que precisei guardar para o Dalmo decidir de manhã. Nada disso bloqueia o trabalho em andamento: cada item indica o que já foi feito sem ele.

## Precisa de decisão do usuário

### D1 — Importação do banco de dados real (cutover)
O ADR-027 garante que o `data/opentype.sqlite` da referência seja importável **sem transformação** (mesmo schema). Mas **quando** e **se** importar os dados reais (usuários, sessões, histórico) é decisão operacional: o cutover da web para a API Rust só fica completo com os dados de usuário preservados.
- **Sem decisão, sigo com:** schema idêntico + teste de paridade com fixture sintético + importador validado contra uma cópia do banco da referência (nunca contra o original).
- **Pergunta:** importar o banco real no cutover? Manter os dois bancos (referência + Rust) até validação completa?

### D2 — Ambiente de paridade A/B (F5)
O harness A/B (ADR-028) dispara as mesmas requisições contra a API de referência (`dist/` TS) e contra a API Rust. Precisa da API de referência rodando (Node ≥ 20 + `npm run build && npm start` na pasta de referência, ou dev server).
- **Sem decisão, sigo com:** escrevo o harness e rodo contra a API Rust sozinha; o lado da referência fica pronto para ligar quando o usuário quiser (precisa de porta livre — padrão 3000 da referência; a Rust usará outra porta em teste, ex. 3010, para não conflitar).
- **Pergunta:** pode subir a API de referência localmente para os testes A/B (ela acessa o mesmo `data/opentype.sqlite`)?

### D3 — Porta da API Rust em produção
A referência usa `PORT` default **3000** e a web aponta `BACKEND_URL=http://localhost:3000`.
- **Sem decisão, sigo com:** default **3000** (paridade — a web não muda nada); em testes uso porta efêmera.
- **Pergunta:** confirma 3000 como default, ou prefere outra porta (ex.: 3010) para conviver com a referência sem trocar config?

### D4 — Formato da data no "Cartão de Progresso" (texto colável)
A referência formata `date.toLocaleDateString('pt-BR')` — depende do **fuso do servidor** (não determinístico entre deploys). No Rust, `to_progress_card_string` formata em **UTC** (`DD/MM/YYYY`), estável e testável. Efeito colateral: cartões criados perto da meia-noite no fuso do usuário podem mostrar o dia UTC adjacente no texto colável (o DTO mantém o ISO completo).
- **Sem decisão, sigo com:** UTC. Se preferires o fuso do usuário no texto, é uma linha (o cartão já carrega a data; falta plugar o `Timezone` do usuário na formatação).

## Decisões que tomei sozinho (reversíveis — registrei em TASK_PROGRESS-RS.md)

1. OpenSpec **não** adotado (governança nativa basta; migro se você preferir).
2. Dependências de crate por épico (gate `unused_dependencies` do cargo).
3. Convenção de teste RN: função `snake_case` + doc comment pt-BR.
4. Stack candidata verificada em crates.io em 2026-12-24; doc oficial de cada versão será consultada no épico de uso (regra ADR-025).

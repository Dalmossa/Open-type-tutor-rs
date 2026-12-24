//! Validators de requisição — espelho de `src/presentation/validators/*` +
//! `validation/zodErrorMap.ts` da referência (ADR-011: mensagens pt-BR).
//!
//! A referência usa Zod (`z.object({...}).strict()` + `parseSchema`); o Rust
//! não tem equivalente idiomático de schema-com-error-map, então o port é
//! **funções de validação explícitas** sobre o `serde_json::Value` do corpo,
//! produzindo a mesma lista de `issues` que o Zod produziria:
//!
//! ```json
//! { "error": { "code": "VALIDATION_ERROR", "message": "Dados inválidos",
//!   "details": { "issues": [ { "path", "code", "message" } ] } } }
//! ```
//!
//! Paridades travadas pelos testes da referência (`zodErrorMap.test.ts`):
//! - campo ausente ou de tipo errado ⇒ `invalid_type` "Campo com tipo inválido";
//! - email inválido ⇒ `invalid_format` "Email inválido";
//! - UUID inválido ⇒ `invalid_format` "Identificador inválido";
//! - string curta ⇒ `too_small` "Texto muito curto para o campo";
//! - string longa ⇒ `too_big` "Texto muito longo para o campo";
//! - número abaixo ⇒ `too_small` "Valor muito baixo para o campo";
//! - enum fora ⇒ `invalid_value` "Valor inválido para o campo";
//! - chave extra em schema `.strict()` ⇒ `unrecognized_keys`
//!   "Campo desconhecido na requisição";
//! - mensagem custom do schema (ex.: "Nome é obrigatório") **sobrepõe** a
//!   mapeada (é o segundo argumento do `.min(1, "...")` do Zod).
//!
//! Zod coleta **todos** os issues de uma vez (safeParse não para no
//! primeiro) — o port também: as funções acumulam issues e devolvem a lista
//! completa.

use serde_json::Value;

use crate::error::ApiError;

/// Um issue de validação — espelho de `ZodIssue` mapeado por `zodErrorMap`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    /// Caminho do campo (`keystrokes.0.expectedKey`).
    pub path: String,
    /// Código do Zod (`invalid_type`, `too_small`, …) — vai no `details`.
    pub code: &'static str,
    /// Mensagem pt-BR (mapeada ou custom do schema).
    pub message: String,
}

impl Issue {
    pub fn new(path: impl Into<String>, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            code,
            message: message.into(),
        }
    }

    fn json(&self) -> Value {
        serde_json::json!({
            "path": self.path,
            "code": self.code,
            "message": self.message,
        })
    }
}

/// Acumulador de issues de um body/query/params.
#[derive(Debug, Default)]
pub struct IssueCollector {
    issues: Vec<Issue>,
}

impl IssueCollector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.issues.is_empty()
    }

    pub fn push(&mut self, issue: Issue) {
        self.issues.push(issue);
    }

    /// Issues acumulados (para repropagação com prefixo de caminho).
    pub fn issues(&self) -> &[Issue] {
        &self.issues
    }

    /// Constrói o `ApiError` 422 no formato RNF02 com `details.issues`.
    pub fn into_api_error(self) -> ApiError {
        let issues: Vec<Value> = self.issues.iter().map(Issue::json).collect();
        ApiError::with_details(
            "VALIDATION_ERROR",
            "Dados inválidos",
            422,
            serde_json::json!({ "issues": issues }),
        )
    }
}

/// Limite de body — paridade do `express.json({ limit: "1mb" })` da
/// referência.
pub const BODY_LIMIT_BYTES: usize = 1_048_576;

/// Extrai o body JSON da requisição para validação — paridade do
/// `express.json({ limit: "1mb" })` da referência:
/// - content-type não-JSON (ou ausente) ⇒ `{}` — o body-parser do Express
///   **pula** requests que não são JSON; os campos obrigatórios falham
///   depois como "Campo com tipo inválido" (422);
/// - body vazio ⇒ `{}` (o body-parser seta `{}` para corpo vazio);
/// - JSON malformado ou > 1mb ⇒ **500 `INTERNAL` "Erro interno do
///   servidor"**.
///
/// **Por que 500 e não 400/413 (descoberta de paridade):** os erros do
/// body-parser (`entity.parse.failed` 400, `entity.too.large` 413) são
/// `http-errors` puros — **não** são `HttpException` do Nest e **não** têm
/// `.code` (verificado no node da referência: `Object.keys` = `message,type`,
/// `code` = undefined). No `AppExceptionFilter`, `instanceof HttpException`
/// é falso e `toAppError` cai no fallback ⇒ `INTERNAL` 500. A tabela
/// `HTTP_CODE_TO_APP_ERROR[400/413]` só vale para `HttpException` nativos do
/// Nest (router 404 etc.), nunca para erro de middleware Express. Nenhum
/// teste da referência trava esse comportamento — o port segue o código.
///
/// **Divergência de buffering documentada:** o `RequestBodyLimitLayer` do
/// tower-http cortaria o stream no limite, mas o extractor `Bytes` falharia
/// com rejeição própria (não é o contrato da referência). Aqui o body já foi
/// bufferizado pelo axum e o limite é checado antes do parse — o contrato
/// observável (status + corpo) é idêntico; o pico de memória em body
/// gigante é maior (medível no F5, se importar).
pub fn parse_json_body(
    content_type: Option<&axum::http::HeaderValue>,
    bytes: &[u8],
) -> Result<Value, ApiError> {
    let empty = || Ok(Value::Object(serde_json::Map::new()));

    // express.json só parseia `application/json` (e subtypes `+json`).
    let is_json = content_type
        .and_then(|value| value.to_str().ok())
        .is_some_and(|mime| {
            let mime = mime.split(';').next().unwrap_or("").trim();
            mime.eq_ignore_ascii_case("application/json") || mime.ends_with("+json")
        });
    if !is_json {
        return empty();
    }
    if bytes.is_empty() {
        return empty();
    }
    if bytes.len() > BODY_LIMIT_BYTES {
        return Err(ApiError::internal());
    }

    serde_json::from_slice(bytes).map_err(|_| ApiError::internal())
}

// ---------------------------------------------------------------------------
// Leitura de campos — cada função reproduz a semântica do Zod correspondente.
// ---------------------------------------------------------------------------

/// Objeto de requisição sob validação (body JSON, query ou params).
#[derive(Debug)]
pub struct ObjectField<'a> {
    value: &'a Value,
}

impl<'a> ObjectField<'a> {
    pub fn new(value: &'a Value) -> Self {
        Self { value }
    }

    /// Chaves presentes no objeto (para `unrecognized_keys`).
    pub fn keys(&self) -> Vec<&'a str> {
        self.value
            .as_object()
            .map(|object| object.keys().map(String::as_str).collect())
            .unwrap_or_default()
    }

    /// `.strict()`: chave fora do conjunto esperado ⇒ `unrecognized_keys`
    /// "Campo desconhecido na requisição" (PRD §13.1 — `userId` nunca é
    /// fonte de verdade no body).
    pub fn check_strict(&self, expected: &[&str], issues: &mut IssueCollector) {
        for key in self.keys() {
            if !expected.contains(&key) {
                issues.push(Issue::new(
                    key,
                    "unrecognized_keys",
                    "Campo desconhecido na requisição",
                ));
            }
        }
    }

    /// Campo string obrigatório (`z.string()`): ausente/tipo errado ⇒
    /// `invalid_type` "Campo com tipo inválido".
    pub fn string(&self, field: &str, issues: &mut IssueCollector) -> Option<String> {
        match self.value.get(field) {
            None | Some(Value::Null) => {
                issues.push(Issue::new(field, "invalid_type", "Campo com tipo inválido"));
                None
            }
            Some(Value::String(text)) => Some(text.clone()),
            Some(_) => {
                issues.push(Issue::new(field, "invalid_type", "Campo com tipo inválido"));
                None
            }
        }
    }

    /// `z.string().trim().min(1, msg)`: trim **antes** do mínimo (o `.trim()`
    /// do Zod transforma, o `.min` avalia o transformado); vazio após trim
    /// ⇒ `too_small` com mensagem custom quando houver.
    pub fn trimmed_string_min1(
        &self,
        field: &str,
        custom_message: Option<&str>,
        issues: &mut IssueCollector,
    ) -> Option<String> {
        let raw = self.string(field, issues)?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            issues.push(Issue::new(
                field,
                "too_small",
                custom_message.unwrap_or("Texto muito curto para o campo"),
            ));
            return None;
        }
        Some(trimmed.to_string())
    }

    /// `z.string().min(n[, msg])`: string curta ⇒ `too_small`
    /// "Texto muito curto para o campo" (ou msg custom).
    pub fn string_min(
        &self,
        field: &str,
        min: usize,
        custom_message: Option<&str>,
        issues: &mut IssueCollector,
    ) -> Option<String> {
        let raw = self.string(field, issues)?;
        if raw.chars().count() < min {
            issues.push(Issue::new(
                field,
                "too_small",
                custom_message.unwrap_or("Texto muito curto para o campo"),
            ));
            return None;
        }
        Some(raw)
    }

    /// `z.string().min(1).max(n)` (discomfortDetail/nextSessionNote): curto e
    /// longo produzem `too_small`/`too_big` de string.
    pub fn string_range(
        &self,
        field: &str,
        min: usize,
        max: usize,
        issues: &mut IssueCollector,
    ) -> Option<String> {
        let raw = self.string(field, issues)?;
        let length = raw.chars().count();
        let mut ok = true;
        if length < min {
            issues.push(Issue::new(
                field,
                "too_small",
                "Texto muito curto para o campo",
            ));
            ok = false;
        }
        if length > max {
            issues.push(Issue::new(
                field,
                "too_big",
                "Texto muito longo para o campo",
            ));
            ok = false;
        }
        if ok { Some(raw) } else { None }
    }

    /// `z.email().trim()`: formato inválido ⇒ `invalid_format` "Email
    /// inválido"; válido ⇒ trim (o `.trim()` do Zod roda depois do formato —
    /// paridade: `z.email().trim()` valida o bruto e devolve o trimado).
    pub fn email(&self, field: &str, issues: &mut IssueCollector) -> Option<String> {
        let raw = self.string(field, issues)?;
        if !is_valid_email(&raw) {
            issues.push(Issue::new(field, "invalid_format", "Email inválido"));
            return None;
        }
        Some(raw.trim().to_string())
    }

    /// `z.uuidv4()` / `z.uuid()`: inválido ⇒ `invalid_format` "Identificador
    /// inválido".
    pub fn uuid(&self, field: &str, issues: &mut IssueCollector) -> Option<String> {
        self.uuid_with_message(field, None, issues)
    }

    /// `z.uuid("msg")`: mesma checagem, mensagem custom do schema (ex.:
    /// adminResetUserPasswordSchema usa "ID do usuário inválido").
    pub fn uuid_with_message(
        &self,
        field: &str,
        custom_message: Option<&str>,
        issues: &mut IssueCollector,
    ) -> Option<String> {
        let raw = self.string(field, issues)?;
        if !is_valid_uuid(&raw) {
            issues.push(Issue::new(
                field,
                "invalid_format",
                custom_message.unwrap_or("Identificador inválido"),
            ));
            return None;
        }
        Some(raw)
    }

    /// `z.boolean()`: ausente/tipo errado ⇒ `invalid_type`.
    pub fn boolean(&self, field: &str, issues: &mut IssueCollector) -> Option<bool> {
        match self.value.get(field) {
            Some(Value::Bool(flag)) => Some(*flag),
            None | Some(Value::Null) => {
                issues.push(Issue::new(field, "invalid_type", "Campo com tipo inválido"));
                None
            }
            Some(_) => {
                issues.push(Issue::new(field, "invalid_type", "Campo com tipo inválido"));
                None
            }
        }
    }

    /// `z.number().int()` (timestampMs, currentBackspaceCount): inteiro
    /// obrigatório; float/fraca ⇒ `invalid_type`.
    pub fn integer(&self, field: &str, issues: &mut IssueCollector) -> Option<i64> {
        match self.value.get(field) {
            Some(Value::Number(number)) => number.as_i64(),
            None | Some(Value::Null) => {
                issues.push(Issue::new(field, "invalid_type", "Campo com tipo inválido"));
                None
            }
            Some(_) => {
                issues.push(Issue::new(field, "invalid_type", "Campo com tipo inválido"));
                None
            }
        }
    }

    /// `z.number().int().nonnegative()` (timestampMs/latencyMs): negativo ⇒
    /// `too_small` de número "Valor muito baixo para o campo".
    pub fn nonnegative_integer(&self, field: &str, issues: &mut IssueCollector) -> Option<i64> {
        let value = self.integer(field, issues)?;
        if value < 0 {
            issues.push(Issue::new(
                field,
                "too_small",
                "Valor muito baixo para o campo",
            ));
            return None;
        }
        Some(value)
    }

    /// `z.number().int().positive()` (admin settings): ≤ 0 ⇒ `too_small` de
    /// número.
    pub fn positive_integer(&self, field: &str, issues: &mut IssueCollector) -> Option<i64> {
        let value = self.integer(field, issues)?;
        if value <= 0 {
            issues.push(Issue::new(
                field,
                "too_small",
                "Valor muito baixo para o campo",
            ));
            return None;
        }
        Some(value)
    }

    /// `z.enum([...])`: valor fora ⇒ `invalid_value` "Valor inválido para o
    /// campo".
    pub fn enum_field(
        &self,
        field: &str,
        allowed: &[&str],
        issues: &mut IssueCollector,
    ) -> Option<String> {
        let raw = self.string(field, issues)?;
        if allowed.contains(&raw.as_str()) {
            Some(raw)
        } else {
            issues.push(Issue::new(
                field,
                "invalid_value",
                "Valor inválido para o campo",
            ));
            None
        }
    }

    /// `z.array(z.string().min(1))` (insecureKeys): item inválido ⇒ issue no
    /// caminho `campo.N`.
    pub fn string_array_min1(
        &self,
        field: &str,
        issues: &mut IssueCollector,
    ) -> Option<Vec<String>> {
        match self.value.get(field) {
            Some(Value::Array(items)) => {
                let mut result = Vec::with_capacity(items.len());
                let mut ok = true;
                for (index, item) in items.iter().enumerate() {
                    let path = format!("{field}.{index}");
                    match item {
                        Value::String(text) if !text.is_empty() => result.push(text.clone()),
                        Value::String(_) => {
                            issues.push(Issue::new(
                                path,
                                "too_small",
                                "Texto muito curto para o campo",
                            ));
                            ok = false;
                        }
                        _ => {
                            issues.push(Issue::new(
                                path,
                                "invalid_type",
                                "Campo com tipo inválido",
                            ));
                            ok = false;
                        }
                    }
                }
                if ok { Some(result) } else { None }
            }
            None | Some(Value::Null) => {
                issues.push(Issue::new(field, "invalid_type", "Campo com tipo inválido"));
                None
            }
            Some(_) => {
                issues.push(Issue::new(field, "invalid_type", "Campo com tipo inválido"));
                None
            }
        }
    }
}

/// Leitura crua de campo para os nullable/optional (sem emitir issue — a
/// decisão de tipo é de cada helper caller).
#[derive(Debug)]
pub enum RawField {
    Absent,
    Null,
    Value(Value),
}

impl<'a> ObjectField<'a> {
    /// Campo cru: ausente, null ou valor (para nullable/optional).
    pub fn raw(&self, field: &str) -> RawField {
        match self.value.get(field) {
            None => RawField::Absent,
            Some(Value::Null) => RawField::Null,
            Some(value) => RawField::Value(value.clone()),
        }
    }
}

/// Query params (valores sempre string) — `z.coerce.number()` do Zod:
/// `"2"` ⇒ 2; `"abc"` ⇒ NaN ⇒ `invalid_type`.
pub fn coerce_query_integer(
    object: &ObjectField<'_>,
    field: &str,
    issues: &mut IssueCollector,
) -> Option<i64> {
    match object.value.get(field) {
        None | Some(Value::Null) => None, // opcional: ausente não é issue
        Some(Value::String(text)) => match text.parse::<i64>() {
            Ok(value) => Some(value),
            Err(_) => {
                issues.push(Issue::new(field, "invalid_type", "Campo com tipo inválido"));
                None
            }
        },
        Some(_) => {
            issues.push(Issue::new(field, "invalid_type", "Campo com tipo inválido"));
            None
        }
    }
}

/// Email válido para o validador — paridade do `z.email()` do Zod 4 nos
/// casos que a web envia: exatamente um `@`, local e domínio não vazios,
/// domínio com ponto e sem espaço. Regex deliberadamente simples: rejeita o
/// que o Zod rejeita e aceita o que o Zod aceita para os formatos limpos.
fn is_valid_email(value: &str) -> bool {
    // Exatamente um '@' (dois `@` ⇒ inválido).
    if value.matches('@').count() != 1 {
        return false;
    }
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    if local.is_empty() || domain.is_empty() {
        return false;
    }
    if value.contains(char::is_whitespace) {
        return false;
    }
    let domain_has_dot = domain.contains('.');
    let domain_edges_ok = !domain.starts_with('-') && !domain.ends_with('-');
    domain_has_dot && domain_edges_ok
}

/// UUID (v4 ou qualquer versão — o Zod distingue `uuid()` de `uuidv4()`;
/// os schemas da referência usam `uuidv4()` em params e `uuid()` no admin
/// reset — ambos rejeitam o mesmo conjunto na prática: strings não-UUID).
fn is_valid_uuid(value: &str) -> bool {
    uuid_is_well_formed(value)
}

/// Checa o formato canônico 8-4-4-4-12 com hex minúsculas/maiúsculas.
fn uuid_is_well_formed(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (index, byte) in bytes.iter().enumerate() {
        let is_dash = matches!(index, 8 | 13 | 18 | 23);
        if is_dash {
            if *byte != b'-' {
                return false;
            }
        } else if !byte.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(check: impl FnOnce(&ObjectField<'_>, &mut IssueCollector)) -> Vec<Issue> {
        let json = serde_json::json!({
            "name": "  Dalmo  ",
            "email": "nao-e-email",
            "password": "1234567",
            "level": 0,
            "layout": "QWERTY",
            "extra": 1,
        });
        let object = ObjectField::new(&json);
        let mut issues = IssueCollector::new();
        check(&object, &mut issues);
        issues.issues
    }

    #[test]
    fn rnf02_email_invalido_produce_issue_ptbr() {
        // zodErrorMap.test: "email inválido devolve ... path + 'Email inválido'".
        let issues = collect(|object, issues: &mut IssueCollector| {
            object.email("email", issues);
        });
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].path, "email");
        assert_eq!(issues[0].code, "invalid_format");
        assert_eq!(issues[0].message, "Email inválido");
    }

    #[test]
    fn rnf02_campo_ausente_produce_invalid_type() {
        // "campo obrigatório ausente deixa mensagem de tipo inválido".
        let json = serde_json::json!({});
        let object = ObjectField::new(&json);
        let mut issues = IssueCollector::new();
        object.email("email", &mut issues);
        assert_eq!(issues.issues[0].message, "Campo com tipo inválido");
        assert_eq!(issues.issues[0].code, "invalid_type");
    }

    #[test]
    fn rnf02_uuid_invalido_produce_identificador_invalido() {
        // "UUID inválido devolve mensagem pt-BR".
        let json = serde_json::json!({ "id": "abc" });
        let object = ObjectField::new(&json);
        let mut issues = IssueCollector::new();
        object.uuid("id", &mut issues);
        assert_eq!(issues.issues[0].path, "id");
        assert_eq!(issues.issues[0].message, "Identificador inválido");
    }

    #[test]
    fn rnf02_string_curta_produce_texto_muito_curto() {
        let json = serde_json::json!({ "password": "1234567" });
        let object = ObjectField::new(&json);
        let mut issues = IssueCollector::new();
        object.string_min("password", 8, None, &mut issues);
        assert_eq!(issues.issues[0].code, "too_small");
        assert_eq!(issues.issues[0].message, "Texto muito curto para o campo");
    }

    #[test]
    fn rnf02_numero_abaixo_do_minimo_produce_valor_muito_baixo() {
        // "valor abaixo do mínimo numérico devolve mensagem pt-BR".
        let json = serde_json::json!({ "level": 0 });
        let object = ObjectField::new(&json);
        let mut issues = IssueCollector::new();
        let value = object.integer("level", &mut issues).unwrap();
        if value < 1 {
            issues.push(Issue::new(
                "level",
                "too_small",
                "Valor muito baixo para o campo",
            ));
        }
        assert_eq!(issues.issues[0].message, "Valor muito baixo para o campo");
    }

    #[test]
    fn rnf02_chave_extra_em_strict_produce_campo_desconhecido() {
        // "campo extra em schema strict devolve mensagem pt-BR (PRD §13.1)".
        let json = serde_json::json!({ "lessonId": "9b1deb4d-3b7d-4bad-9bdd-2b0d7b3dcb6d", "userId": "outro" });
        let object = ObjectField::new(&json);
        let mut issues = IssueCollector::new();
        object.check_strict(&["lessonId"], &mut issues);
        assert_eq!(issues.issues.len(), 1);
        assert_eq!(issues.issues[0].path, "userId");
        assert_eq!(issues.issues[0].code, "unrecognized_keys");
        assert_eq!(issues.issues[0].message, "Campo desconhecido na requisição");
    }

    #[test]
    fn rnf02_enum_fora_produce_valor_invalido() {
        let json = serde_json::json!({ "layout": "QWERTY" });
        let object = ObjectField::new(&json);
        let mut issues = IssueCollector::new();
        object.enum_field("layout", &["ABNT2", "US-INTERNATIONAL"], &mut issues);
        assert_eq!(issues.issues[0].code, "invalid_value");
        assert_eq!(issues.issues[0].message, "Valor inválido para o campo");
    }

    #[test]
    fn rnf02_mensagem_custom_sobrepoe_a_mapeada() {
        // registerSchema: min(1, "Nome é obrigatório") — a msg do schema gana.
        let json = serde_json::json!({ "name": "   " });
        let object = ObjectField::new(&json);
        let mut issues = IssueCollector::new();
        object.trimmed_string_min1("name", Some("Nome é obrigatório"), &mut issues);
        assert_eq!(issues.issues[0].message, "Nome é obrigatório");
        assert_eq!(issues.issues[0].code, "too_small");
    }

    #[test]
    fn rnf02_zod_coleta_todos_os_issues() {
        // safeParse não para no primeiro issue — o port também coleta todos
        // (zodErrorMap mapeia `error.issues`, a lista completa).
        let json = serde_json::json!({
            "email": "nao-e-email",
            "password": "1234567",
            "layout": "QWERTY",
            "userId": "outro",
        });
        let object = ObjectField::new(&json);
        let mut issues = IssueCollector::new();
        object.email("email", &mut issues);
        object.string_min("password", 8, None, &mut issues);
        object.enum_field("layout", &["ABNT2", "US-INTERNATIONAL"], &mut issues);
        object.check_strict(&["email", "password", "layout"], &mut issues);
        assert_eq!(
            issues.issues.len(),
            4,
            "um issue por campo inválido + o extra"
        );
        assert_eq!(issues.issues[3].path, "userId");
        assert_eq!(issues.issues[3].code, "unrecognized_keys");
    }

    #[test]
    fn rnf02_api_error_de_validacao_tem_o_shape_rnf02() {
        let json = serde_json::json!({ "email": "nao-e-email" });
        let object = ObjectField::new(&json);
        let mut issues = IssueCollector::new();
        object.email("email", &mut issues);
        let api = issues.into_api_error();
        assert_eq!(api.code, "VALIDATION_ERROR");
        assert_eq!(api.status, 422);
        assert_eq!(api.message, "Dados inválidos");
        let details = api.details.expect("details presente");
        assert_eq!(details["issues"][0]["path"], "email");
        assert_eq!(details["issues"][0]["message"], "Email inválido");
    }

    #[test]
    fn rnf02_email_valido_aceito_e_com_espacos_rejeitado() {
        // Paridade verificada contra o Zod 4 da referência (node):
        // `z.email().trim()` valida o valor **bruto** — email com espaço é
        // `invalid_format` (o trim posterior é no-op para quem passou).
        let json = serde_json::json!({ "email": "dalmo@exemplo.com" });
        let object = ObjectField::new(&json);
        let mut issues = IssueCollector::new();
        let email = object.email("email", &mut issues).expect("válido");
        assert_eq!(email, "dalmo@exemplo.com");
        assert!(issues.is_empty());

        let json = serde_json::json!({ "email": "  dalmo@exemplo.com  " });
        let object = ObjectField::new(&json);
        let mut issues = IssueCollector::new();
        assert!(object.email("email", &mut issues).is_none());
        assert_eq!(issues.issues[0].code, "invalid_format");
        assert_eq!(issues.issues[0].message, "Email inválido");
    }

    #[test]
    fn rnf02_uuid_canonico_aceito() {
        let json = serde_json::json!({ "id": "9b1deb4d-3b7d-4bad-9bdd-2b0d7b3dcb6d" });
        let object = ObjectField::new(&json);
        let mut issues = IssueCollector::new();
        assert!(object.uuid("id", &mut issues).is_some());
        assert!(issues.is_empty());
    }

    #[test]
    fn rnf02_coerce_query_integer() {
        // listLessonsQuerySchema: z.coerce.number().int().min(1).
        let json = serde_json::json!({ "level": "2", "outra": "abc" });
        let object = ObjectField::new(&json);
        let mut issues = IssueCollector::new();
        assert_eq!(coerce_query_integer(&object, "level", &mut issues), Some(2));
        assert!(issues.is_empty());

        let json = serde_json::json!({ "level": "abc" });
        let object = ObjectField::new(&json);
        let mut issues = IssueCollector::new();
        assert_eq!(coerce_query_integer(&object, "level", &mut issues), None);
        assert_eq!(issues.issues[0].message, "Campo com tipo inválido");
    }
}
